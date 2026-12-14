//! Decoding types: what a decoded value must be, compiled from type
//! annotations by the Python package.

use std::collections::HashMap;
use std::sync::Arc;

use crate::address::AddressMap;
use pyo3::PyTraverseError;
use pyo3::exceptions::PyValueError;
use pyo3::gc::PyVisit;
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::PyTzInfoAccess;
use pyo3::types::{
    PyBool, PyDate, PyDateTime, PyDict, PyFloat, PyFrozenSet, PyInt, PyList, PySet, PyString,
    PyTuple, PyType,
};

/// The container a Hessian list decodes into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Items {
    List,
    Tuple,
    Set,
    FrozenSet,
}

/// The types of a generic class's fields for one choice of its type
/// parameters, such as `item: Address` for `Box[Address]`, by attribute.
#[derive(Debug)]
pub struct Fields {
    pub types: HashMap<String, Type>,
    /// The annotation they come from, such as `Box[Address]`, which names
    /// them wherever it is compiled from.
    pub annotation: Py<PyAny>,
}

/// What a decoded value must be, and how containers are built.
#[derive(Debug)]
pub enum Type {
    /// Any value, decoded as without a type.
    Any,
    /// `None` only.
    Null,
    /// An instance of a class: a scalar, a JDK value, or a declared,
    /// registered, or converted class, with its field types where its type
    /// parameters are given.
    Is(Py<PyType>, Option<Arc<Fields>>),
    /// A `datetime` that has a UTC offset, or one that has none, as a
    /// `Date` or `LocalDateTime` annotation requires.
    DateTime(bool),
    /// A list, tuple, or set of items of one type.
    Items(Items, Arc<Type>),
    /// A tuple with one type per position.
    Tuple(Arc<[Type]>),
    /// A dict with typed keys and values.
    Map(Arc<Type>, Arc<Type>),
    /// A dict with values typed by string key, as a `TypedDict` declares.
    Keys(Arc<TypedDict>),
    /// A value of any of the members.
    Union(Vec<Type>),
    /// The type of an annotation that contains this position, such as
    /// `Node[int] | None` within `Node[int]`, compiled when a value reaches
    /// it. Never a union member, so selecting a member needs no lookup.
    Ref(Py<PyAny>),
}

/// The keys a `TypedDict` declares: the type of each key's value, and the
/// keys a dict must have.
#[derive(Debug)]
pub struct TypedDict {
    pub types: HashMap<String, Type>,
    pub required: Vec<String>,
    /// The annotation they come from, as for [`Fields`].
    pub annotation: Py<PyAny>,
}

impl Type {
    /// Builds a type from the nested tuples `hessian2._type_plan` returns;
    /// `None` means [`Type::Any`].
    pub fn parse(plan: &Bound<'_, PyAny>) -> PyResult<Self> {
        if plan.is_none() {
            return Ok(Self::Any);
        }
        if let Ok(tag) = plan.cast::<PyString>() {
            return match tag.to_str()? {
                "none" => Ok(Self::Null),
                other => Err(unknown(other)),
            };
        }
        let plan = plan.cast::<PyTuple>()?;
        let members = |index: usize| -> PyResult<Vec<Self>> {
            plan.get_item(index)?
                .try_iter()?
                .map(|item| Self::parse(&item?))
                .collect()
        };
        let boxed = |index: usize| Ok::<_, PyErr>(Arc::new(Self::parse(&plan.get_item(index)?)?));
        let by_key = |index: usize| -> PyResult<HashMap<String, Self>> {
            let mut types = HashMap::new();
            for (key, value) in plan.get_item(index)?.cast::<PyDict>()?.iter() {
                types.insert(
                    key.cast::<PyString>()?.to_str()?.to_owned(),
                    Self::parse(&value)?,
                );
            }
            Ok(types)
        };
        Ok(match plan.get_item(0)?.cast::<PyString>()?.to_str()? {
            "is" => {
                let fields = if plan.len() > 2 {
                    Some(Arc::new(Fields {
                        types: by_key(2)?,
                        annotation: plan.get_item(3)?.unbind(),
                    }))
                } else {
                    None
                };
                Self::Is(plan.get_item(1)?.cast_into::<PyType>()?.unbind(), fields)
            }
            "items" => {
                let items = match plan.get_item(1)?.cast::<PyString>()?.to_str()? {
                    "list" => Items::List,
                    "tuple" => Items::Tuple,
                    "set" => Items::Set,
                    "frozenset" => Items::FrozenSet,
                    other => return Err(unknown(other)),
                };
                Self::Items(items, boxed(2)?)
            }
            "datetime" => Self::DateTime(plan.get_item(1)?.extract()?),
            "tuple" => Self::Tuple(members(1)?.into()),
            "map" => Self::Map(boxed(1)?, boxed(2)?),
            "keys" => Self::Keys(Arc::new(TypedDict {
                types: by_key(1)?,
                required: plan.get_item(2)?.extract()?,
                annotation: plan.get_item(3)?.unbind(),
            })),
            "union" => Self::Union(members(1)?),
            "ref" => Self::Ref(plan.get_item(1)?.unbind()),
            other => return Err(unknown(other)),
        })
    }

    /// Returns the type as an annotation would spell it, for error messages.
    pub fn describe(&self, py: Python<'_>) -> String {
        let all =
            |types: &[Self]| -> Vec<String> { types.iter().map(|t| t.describe(py)).collect() };
        match self {
            Self::Any => "Any".to_owned(),
            Self::Null => "None".to_owned(),
            Self::DateTime(aware) => datetime_kind(*aware).to_owned(),
            Self::Is(ty, _) => ty
                .bind(py)
                .qualname()
                .map_or_else(|_| "?".to_owned(), |name| name.to_string()),
            Self::Items(items, item) => {
                let name = match items {
                    Items::List => "list",
                    Items::Tuple => "tuple",
                    Items::Set => "set",
                    Items::FrozenSet => "frozenset",
                };
                match (items, &**item) {
                    (_, Self::Any) => name.to_owned(),
                    (Items::Tuple, item) => format!("tuple[{}, ...]", item.describe(py)),
                    (_, item) => format!("{name}[{}]", item.describe(py)),
                }
            }
            Self::Tuple(items) => format!("tuple[{}]", all(items).join(", ")),
            Self::Map(..) | Self::Keys(..) => "dict".to_owned(),
            Self::Union(members) => all(members).join(" | "),
            Self::Ref(annotation) => annotation.bind(py).to_string(),
        }
    }

    /// Returns whether `None` is a value of the type.
    pub fn allows_null(&self) -> bool {
        self.members()
            .iter()
            .any(|member| matches!(member, Self::Null))
    }

    /// Returns the type, or the first member of a union, that `pick` selects.
    pub fn member(&self, pick: impl Fn(&Self) -> bool) -> Option<&Self> {
        self.members().iter().find(|member| pick(member))
    }

    /// Returns the classes the type, or the members of a union, name, with
    /// their field types where given.
    pub fn classes(&self) -> impl Iterator<Item = (&Py<PyType>, Option<&Arc<Fields>>)> {
        self.members().iter().filter_map(|member| match member {
            Self::Is(ty, fields) => Some((ty, fields.as_ref())),
            _ => None,
        })
    }

    /// Returns whether the type, or a member of a union, is a
    /// [`Type::DateTime`] that `value` fits.
    pub fn holds_datetime(&self, value: &Bound<'_, PyAny>) -> bool {
        let aware = aware_datetime(value);
        aware.is_some()
            && self
                .members()
                .iter()
                .any(|member| matches!(member, Self::DateTime(a) if Some(*a) == aware))
    }

    /// Returns whether the type, or a member of a union, is a
    /// [`Type::DateTime`].
    pub fn takes_datetimes(&self) -> bool {
        self.members()
            .iter()
            .any(|member| matches!(member, Self::DateTime(_)))
    }

    fn members(&self) -> &[Self] {
        match self {
            Self::Union(members) => members,
            other => std::slice::from_ref(other),
        }
    }

    /// Returns whether a value already decoded, as a back-reference is,
    /// fits the type, given the type its contents were first decoded as.
    ///
    /// A value has one type: the one it was first decoded as. Its contents
    /// are not walked again, so a back-reference to a list, dict, tuple, or
    /// instance of a generic class fits only that same type, or one that
    /// takes any contents, such as `list`. Scalars and instances of other
    /// classes are checked by class: their fields were checked when they
    /// were built, whatever position they filled.
    ///
    /// # Errors
    ///
    /// As for [`lookup`], when a [`Type::Ref`] is first resolved.
    pub fn fits<'py>(
        &self,
        value: &Bound<'py, PyAny>,
        decoded: Option<&Self>,
        resolved: &mut Resolved<'py>,
    ) -> PyResult<bool> {
        let same = |resolved: &mut Resolved<'py>| match decoded {
            Some(decoded) => decoded.same(self, resolved, 0),
            None => Ok(false),
        };
        Ok(match self {
            Self::Any => true,
            Self::Null => value.is_none(),
            Self::DateTime(aware) => aware_datetime(value) == Some(*aware),
            Self::Is(ty, fields) => {
                accepts(ty.bind(value.py()), value)
                    && match fields {
                        None => true,
                        // A registered subclass keeps the position's fields.
                        Some(fields) => matches!(
                            decoded,
                            Some(Self::Is(_, Some(found)))
                                if same_annotation(&found.annotation, &fields.annotation)
                        ),
                    }
            }
            Self::Items(items, item) => {
                let exact = match items {
                    Items::List => value.is_exact_instance_of::<PyList>(),
                    Items::Tuple => value.is_exact_instance_of::<PyTuple>(),
                    Items::Set => value.is_exact_instance_of::<PySet>(),
                    Items::FrozenSet => value.is_exact_instance_of::<PyFrozenSet>(),
                };
                exact && (matches!(**item, Self::Any) || same(resolved)?)
            }
            Self::Tuple(_) => value.is_exact_instance_of::<PyTuple>() && same(resolved)?,
            Self::Map(key, item) => {
                value.is_exact_instance_of::<PyDict>()
                    && (matches!((&**key, &**item), (Self::Any, Self::Any)) || same(resolved)?)
            }
            Self::Keys(_) => value.is_exact_instance_of::<PyDict>() && same(resolved)?,
            Self::Union(members) => {
                for member in members {
                    if member.fits(value, decoded, resolved)? {
                        return Ok(true);
                    }
                }
                false
            }
            Self::Ref(annotation) => resolved
                .resolve(annotation)?
                .get()
                .0
                .fits(value, decoded, resolved)?,
        })
    }

    /// Visits the classes the type refers to, for an owner's `__traverse__`.
    pub fn traverse(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        match self {
            Self::Any | Self::Null | Self::DateTime(_) => Ok(()),
            Self::Is(ty, fields) => {
                visit.call(ty)?;
                if let Some(fields) = fields {
                    visit.call(&fields.annotation)?;
                    fields.types.values().try_for_each(|t| t.traverse(visit))?;
                }
                Ok(())
            }
            Self::Items(_, item) => item.traverse(visit),
            Self::Map(key, value) => {
                key.traverse(visit)?;
                value.traverse(visit)
            }
            Self::Tuple(types) => types.iter().try_for_each(|t| t.traverse(visit)),
            Self::Union(types) => types.iter().try_for_each(|t| t.traverse(visit)),
            Self::Keys(keys) => {
                visit.call(&keys.annotation)?;
                keys.types.values().try_for_each(|t| t.traverse(visit))
            }
            Self::Ref(annotation) => visit.call(annotation),
        }
    }

    /// Returns whether two types describe the same values: classes by
    /// identity; TypedDicts and generic classes with type arguments by the
    /// annotation that names them; [`Type::Ref`]s by annotation, or else by
    /// what they resolve to; the rest by structure. `depth` counts the
    /// references resolved on the way here.
    fn same<'py>(
        &self,
        other: &Self,
        resolved: &mut Resolved<'py>,
        depth: usize,
    ) -> PyResult<bool> {
        Ok(match (self, other) {
            (Self::Any, Self::Any) | (Self::Null, Self::Null) => true,
            (Self::DateTime(a), Self::DateTime(b)) => a == b,
            (Self::Is(a, f), Self::Is(b, g)) => {
                a.as_ptr() == b.as_ptr()
                    && match (f, g) {
                        (None, None) => true,
                        (Some(f), Some(g)) => same_annotation(&f.annotation, &g.annotation),
                        _ => false,
                    }
            }
            (Self::Keys(a), Self::Keys(b)) => same_annotation(&a.annotation, &b.annotation),
            (Self::Ref(a), Self::Ref(b)) if same_annotation(a, b) => true,
            (Self::Items(a, x), Self::Items(b, y)) => a == b && x.same(y, resolved, depth)?,
            (Self::Map(a, x), Self::Map(b, y)) => {
                a.same(b, resolved, depth)? && x.same(y, resolved, depth)?
            }
            (Self::Tuple(a), Self::Tuple(b)) => {
                if a.len() != b.len() {
                    return Ok(false);
                }
                for (a, b) in a.iter().zip(b.iter()) {
                    if !a.same(b, resolved, depth)? {
                        return Ok(false);
                    }
                }
                true
            }
            // Members in any order, as Python compares unions; two may be
            // the same, as int | Long compiles, so each side must cover the
            // other.
            (Self::Union(a), Self::Union(b)) => {
                covers(a, b, resolved, depth)? && covers(b, a, resolved, depth)?
            }
            (Self::Ref(annotation), other) | (other, Self::Ref(annotation)) => {
                // shortcut: only aliases that refer to each other without a
                // TypedDict or generic class between them nest this deep;
                // they compare as different past it.
                if depth >= MAX_RESOLVED {
                    return Ok(false);
                }
                let ty = resolved.resolve(annotation)?;
                ty.get().0.same(other, resolved, depth + 1)?
            }
            _ => false,
        })
    }
}

/// Returns whether `value` is an aware `datetime`, one with a UTC offset,
/// or `None` when it is no `datetime`.
pub fn aware_datetime(value: &Bound<'_, PyAny>) -> Option<bool> {
    let value = value.cast::<PyDateTime>().ok()?;
    let Some(tzinfo) = value.get_tzinfo() else {
        return Some(false);
    };
    Some(crate::time::utc_offset(&tzinfo, value.clone().into_any()).is_ok_and(|o| o.is_some()))
}

/// Returns how a message names a datetime that is `aware` or not.
pub fn datetime_kind(aware: bool) -> &'static str {
    if aware {
        "aware datetime"
    } else {
        "naive datetime"
    }
}

fn unknown(kind: &str) -> PyErr {
    PyValueError::new_err(format!("unknown type plan {kind:?}"))
}

/// Returns whether a decoded scalar or object is an instance of `ty`, as
/// msgspec's strict mode judges it: a `bool` is not an `int`, and a
/// `datetime` is not a `date`.
pub fn accepts(ty: &Bound<'_, PyType>, value: &Bound<'_, PyAny>) -> bool {
    let py = ty.py();
    if ty.is(py.get_type::<PyInt>()) {
        return value.is_instance_of::<PyInt>() && !value.is_instance_of::<PyBool>();
    }
    if ty.is(py.get_type::<PyDate>()) {
        return value.is_instance_of::<PyDate>() && !value.is_instance_of::<PyDateTime>();
    }
    value.is_instance(ty).unwrap_or(false)
}

/// Returns whether values of class `found` fit where `ty` is expected, by
/// the rules of [`accepts`] and [`convert`], without building one.
pub fn admits(ty: &Bound<'_, PyType>, found: &Bound<'_, PyType>) -> bool {
    let py = ty.py();
    let int = py.get_type::<PyInt>();
    let is_int = found.is_subclass(&int).unwrap_or(false)
        && !found.is_subclass(&py.get_type::<PyBool>()).unwrap_or(false);
    if ty.is(&int) {
        return is_int;
    }
    if ty.is(py.get_type::<PyFloat>()) && is_int {
        return true;
    }
    if ty.is(py.get_type::<PyDate>()) {
        return found.is_subclass(ty).unwrap_or(false)
            && !found
                .is_subclass(&py.get_type::<PyDateTime>())
                .unwrap_or(false);
    }
    found.is_subclass(ty).unwrap_or(false)
}

/// Returns `value` as an instance of `ty`, converting an `int` where `ty`
/// is `float` as msgspec does, or `None` when it is not one.
pub fn convert<'py>(
    ty: &Bound<'py, PyType>,
    value: Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    let py = ty.py();
    if ty.is(py.get_type::<PyFloat>())
        && value.is_instance_of::<PyInt>()
        && !value.is_instance_of::<PyBool>()
    {
        // An int beyond float's range fails here, as float(int) does.
        return ty.call1((value,)).map(Some).map_err(|error| {
            crate::DecodeError::new_err(format!("cannot decode as float: {error}"))
        });
    }
    Ok(accepts(ty, &value).then_some(value))
}

/// A compiled type, cached per annotation so each call only looks it up.
#[pyclass(frozen, name = "_Type", module = "hessian2._core")]
pub struct TypeObject(pub Type);

#[pymethods]
impl TypeObject {
    #[new]
    fn new(plan: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self(Type::parse(plan)?))
    }

    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        self.0.traverse(&visit)
    }
}

/// Annotations compiled so far, shared by every codec: a type depends only
/// on the annotation.
static TYPES: PyOnceLock<Py<PyDict>> = PyOnceLock::new();

/// Returns the type for the annotation `annotation`, compiling it with the
/// codec's `_type` method on first use.
///
/// # Errors
///
/// Propagates errors from `_type`, such as an annotation it cannot resolve.
pub fn lookup<'py>(
    codec: &Bound<'py, PyAny>,
    annotation: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, TypeObject>> {
    crate::hint::cached(
        &TYPES,
        codec,
        annotation,
        pyo3::intern!(codec.py(), "_type"),
    )
}

/// The most references one comparison of types resolves in a row.
const MAX_RESOLVED: usize = 32;

/// Returns whether every type in `a` is the same as one in `b`.
fn covers<'py>(
    a: &[Type],
    b: &[Type],
    resolved: &mut Resolved<'py>,
    depth: usize,
) -> PyResult<bool> {
    for a in a {
        let mut found = false;
        for b in b {
            if a.same(b, resolved, depth)? {
                found = true;
                break;
            }
        }
        if !found {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Returns whether two annotations are the same, such as `Node[int]` built
/// twice.
fn same_annotation(a: &Py<PyAny>, b: &Py<PyAny>) -> bool {
    a.as_ptr() == b.as_ptr() || Python::attach(|py| a.bind(py).eq(b.bind(py)).unwrap_or(false))
}

/// The types the [`Type::Ref`]s of one decode's annotations resolve to.
pub struct Resolved<'py> {
    codec: Bound<'py, PyAny>,
    /// By the annotation's address: the type holding the reference keeps
    /// the annotation alive.
    types: AddressMap<Bound<'py, TypeObject>>,
}

impl<'py> Resolved<'py> {
    pub fn new(codec: &Bound<'py, PyAny>) -> Self {
        Self {
            codec: codec.clone(),
            types: AddressMap::default(),
        }
    }

    /// Returns the type of a [`Type::Ref`]'s annotation.
    ///
    /// # Errors
    ///
    /// As for [`lookup`].
    pub fn resolve(&mut self, annotation: &Py<PyAny>) -> PyResult<Bound<'py, TypeObject>> {
        let key = annotation.as_ptr() as usize;
        if let Some(ty) = self.types.get(&key) {
            return Ok(ty.clone());
        }
        let ty = lookup(&self.codec, annotation.bind(self.codec.py()))?;
        self.types.insert(key, ty.clone());
        Ok(ty)
    }
}
