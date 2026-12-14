"""Hessian 2.0 serialization with a Rust core."""

from __future__ import annotations

import datetime
import enum
import sys
from collections.abc import Callable
from typing import Annotated, Any, Literal, TypeVar, final, overload

from ._annotations import (
    _BOXES,
    _CONTAINERS,
    _DECLARATION,
    _MAPPINGS,
    _PRIMITIVE_CODES,
    _ArrayNode,
    _builtin_name,
    _check_name,
    _check_naming,
    _ClassNode,
    _component,
    _Declaration,
    _declaration,
    _field_hints,
    _fields,
    _instance_new,
    _is_named_tuple,
    _is_record,
    _ItemsNode,
    _local_types,
    _MapNode,
    _Node,
    _NoneNode,
    _OtherNode,
    _plan,
    _read,
    _Scoped,
    _specs,
    _Tag,
    _TagNode,
    _tuple_fields,
    _TupleNode,
    _type_plan,
    _UnionNode,
)
from ._core import (
    DecodeError,
    EncodeError,
    HessianObject,
    Reader,
    Typed,
    __version__,
    _Codec,
    _Hint,
    _Type,
)

__all__ = [
    "BigInteger",
    "Codec",
    "Converter",
    "Date",
    "DecodeError",
    "EncodeError",
    "HessianObject",
    "Instant",
    "LocalDateTime",
    "Long",
    "OffsetDateTime",
    "Reader",
    "Typed",
    "ZonedDateTime",
    "__version__",
    "as_object",
    "dumps",
    "dumps_many",
    "java_class",
    "java_name",
    "loads",
    "loads_many",
    "reader",
]

_C = TypeVar("_C", bound=type)

_UNSET: Any = object()


# Where Python values alone cannot tell which Java type a peer expects, and
# the peer does not convert: a Java field or parameter of these types fails
# to decode a small int or a java.util.Date. An annotation with one of these
# writes its values as that type; values stay plain int and datetime.
Long = Annotated[int, _Tag("long", "long")]
BigInteger = Annotated[int, _Tag("big_integer", "java.math.BigInteger")]
# What a datetime is written as by default, aware or naive, named so a
# position can require one: a datetime can be either, as Java's classes cannot.
Date = Annotated[datetime.datetime, _Tag("date", "java.util.Date")]
LocalDateTime = Annotated[
    datetime.datetime, _Tag("local_datetime", "java.time.LocalDateTime")
]
Instant = Annotated[datetime.datetime, _Tag("instant", "java.time.Instant")]
OffsetDateTime = Annotated[
    datetime.datetime, _Tag("offset_datetime", "java.time.OffsetDateTime")
]
ZonedDateTime = Annotated[
    datetime.datetime, _Tag("zoned_datetime", "java.time.ZonedDateTime")
]


def java_class(
    name: str, *, field_naming: Literal["camelCase"] | None = "camelCase"
) -> Callable[[_C], _C]:
    """Declare the Java class that a Python class encodes as.

    Any codec encodes instances of the class without registering it.
    Decoding builds the class where an annotation names it, as in
    ``loads(data, type=cls)`` or a field annotation, and elsewhere, such as
    in ``Any`` positions, only once it is registered with
    :meth:`Codec.register`. Subclasses are not declared by inheritance.
    The decorator records the declaration only, so it may come before or
    after ``@dataclass`` or ``@attrs.define``.

    Args:
        name: The Java class name, such as ``"com.example.User"``.
        field_naming: ``"camelCase"`` sends a field named ``user_name`` as
            ``userName``; ``None`` sends Python names unchanged.

    Returns:
        A class decorator that returns the class unchanged.

    Raises:
        TypeError: If ``name`` is not a string.
        ValueError: If ``name`` is empty or ``field_naming`` is neither
            value.
    """
    _check_name(name)
    _check_naming(field_naming)

    def decorate(cls: _C) -> _C:
        if not isinstance(cls, type):
            raise TypeError(f"java_class decorates a class, not {cls!r}")
        namespace = _local_types(sys._getframe(1))
        setattr(cls, _DECLARATION, _Declaration(name, field_naming, namespace))
        return cls

    return decorate


class Converter:
    """Map any type to a Hessian object through a ``dict`` of its fields.

    Args:
        cls: The Python type; exact instances of it encode through
            ``to_fields``.
        to_fields: Return an instance's fields as a ``dict`` keyed by Java
            field name, in the order they are sent. Called once per object
            in a stream; subsequent references reuse that object.
        from_fields: Build a value from a received ``dict`` of fields.
            All fields are decoded before this runs; a reference back to
            the value during construction raises :class:`DecodeError`.

    Register a converter with its Java class name. For example, a pydantic
    model, validated as it decodes::

        codec.register(
            Converter(User, to_fields=User.model_dump, from_fields=User.model_validate),
            name="com.example.User",
        )
    """

    __slots__ = ("cls", "from_fields", "to_fields")

    def __init__(
        self,
        cls: type,
        to_fields: Callable[[Any], dict[str, Any]],
        from_fields: Callable[[dict[str, Any]], Any],
    ) -> None:
        self.cls = cls
        self.to_fields = to_fields
        self.from_fields = from_fields

    def __repr__(self) -> str:
        return f"Converter({self.cls.__qualname__})"


@final
class Codec(_Codec):
    """A Hessian 2.0 encoder and decoder with registered classes.

    Standard library types map to JDK classes: :class:`decimal.Decimal` to
    ``java.math.BigDecimal``, :class:`uuid.UUID` to ``java.util.UUID``, an
    ``int`` beyond 64 bits to ``java.math.BigInteger``, and :mod:`datetime`
    types to ``java.util.Date`` (aware ``datetime``) or ``java.time`` classes.
    A codec is safe to share between threads; each call keeps its own stream
    state and registration snapshot. Registrations do not change calls in
    progress. User callbacks and shared input objects are not synchronized.

    Encoding writes instances of declared and registered classes. Decoding
    builds an object of a class the wire names when that class is trusted
    where the object appears, and fits the annotation there: an annotation
    trusts the classes it names, through ``type=`` or a field's annotation,
    and :meth:`register` trusts a class wherever it fits, as in ``Any``
    positions and positions annotated with a base class.

    Args:
        unknown_class: What decoding does with an object whose class is
            not registered: ``"raise"`` raises :class:`DecodeError`,
            ``"hessian_object"`` returns a :class:`HessianObject`, and
            ``"dict"`` returns its fields as a ``dict``. It applies where an
            annotation allows any value; ``loads``, ``loads_many``, and
            ``Reader.load`` can override it for one call.
        max_depth: How deeply lists, maps, and objects may nest. Deeper input
            raises :class:`DecodeError`, deeper values :class:`EncodeError`.
            Each level needs stack space; raise it only on threads with a
            large stack.
        max_colliding_keys: How many keys of one map, or items of one set,
            may share a hash value; more raise :class:`DecodeError`. CPython
            hashes numbers, tuples, and most objects the same in every
            process, so a peer can send keys that all share one hash, and
            each such key makes adding the next one slower. Strings, bytes,
            ``None``, bools, and ints within 64 bits are not counted, as a
            peer cannot make many share one hash. ``None`` removes the limit.

    Codec cannot be subclassed: the extension calls its methods to compile
    annotations into types it caches for every codec.
    """

    def __init_subclass__(cls, **kwargs: Any) -> None:
        raise TypeError("Codec cannot be subclassed; wrap a Codec instead")

    @overload
    def register(
        self, tp: Converter, /, *, name: str, replace: bool = False
    ) -> None: ...
    @overload
    def register(
        self,
        tp: Any,
        /,
        *,
        name: str | None = None,
        field_naming: Literal["camelCase"] | None = ...,
        replace: bool = False,
    ) -> None: ...
    def register(
        self,
        tp: Any,
        /,
        *,
        name: str | None = None,
        field_naming: Any = _UNSET,
        replace: bool = False,
    ) -> None:
        """Trust a class: let decoding build it wherever its type fits.

        An annotation that names a class decodes it without registration.
        Register the classes that arrive where no annotation names them: in
        ``Any`` or ``object`` positions, in ``loads`` without ``type=``, and
        as subclasses in positions annotated with their base class. A class
        without a declaration, such as one from another library, is named
        here with ``name=``, for this codec only. Registering the same class
        under the same name again replaces its field naming, or its
        converter, without ``replace``.

        Args:
            tp: A class declared with :func:`java_class`, a class to name
                with ``name``, or a :class:`Converter`.
            name: The Java class name, for a class without a declaration or
                a converter. For a declared class it must match.
            field_naming: For a class named here: ``"camelCase"`` (the
                default) sends ``user_name`` as ``userName``; ``None`` sends
                Python names unchanged.
            replace: Allow replacing what ``name`` or the class ``tp`` is
                already registered to, including the built-in mappings of
                JDK classes.

        Raises:
            TypeError: If ``tp`` is not a class or converter, has no Java
                name, is not one that encodes as an object, or has
                annotations that cannot be resolved.
            ValueError: If a name or class is registered to another, and
                ``replace`` is false; if ``name`` differs from the declared
                one; or if field naming maps several attributes to one wire
                name.

        Decoding builds instances without calling ``__init__``, as
        :mod:`pickle` does for most classes, sets each field as its
        annotation types it, then runs ``__post_init__`` or
        ``__attrs_post_init__`` if defined. An ``Exception`` subclass so
        built has empty ``args``; its ``__post_init__`` can set them.
        """
        if isinstance(tp, Converter):
            if name is None:
                raise TypeError("register a Converter with name=, its Java class name")
            if field_naming is not _UNSET:
                raise TypeError("a Converter's to_fields chooses its field names")
            _check_name(name)
            if tp.cls in (Typed, HessianObject):
                # Encoding writes them as the values they stand for.
                raise TypeError(f"{tp.cls.__name__} cannot have a converter")
            entry = self._converter_entry(name, tp.cls, tp.to_fields, tp.from_fields)
            self._publish([(entry, replace)])
            return
        if not isinstance(tp, type):
            raise TypeError(
                f"register takes a class or a Converter, not {tp!r}; an annotation "
                "decodes the classes it names without registration"
            )
        declared = _declaration(tp)
        if declared is not None:
            if field_naming is not _UNSET:
                raise TypeError(
                    f"{tp.__qualname__} takes its field naming from @java_class"
                )
            if name is not None and name != declared.name:
                raise ValueError(
                    f"{tp.__qualname__} is declared as {declared.name!r}, not {name!r}"
                )
        else:
            if name is None:
                raise TypeError(
                    f"{tp.__qualname__} has no @hessian2.java_class; pass name="
                )
            _check_name(name)
            naming = "camelCase" if field_naming is _UNSET else field_naming
            _check_naming(naming)
            # Only a class defined in a function sees names beyond its module.
            local = "<locals>" in tp.__qualname__
            namespace = _local_types(sys._getframe(1)) if local else {}
            declared = _Declaration(name, naming, namespace)
        self._publish([(self._entry(tp, declared), replace)])

    def java_name(self, tp: Any, /) -> str | None:
        """Return the Java class a type always encodes as, under this codec.

        The name is the one ``Class.getName`` gives, such as
        ``"java.lang.String"`` or ``"[B"``. A type whose values are always
        a Java primitive, as ``float`` is a ``double`` and ``hessian2.Long``
        a ``long``, gives the primitive, which reads into its box as well;
        with ``| None``, which a primitive cannot hold, it gives the box,
        such as ``"java.lang.Long"``. ``tuple[X, ...]`` is a Java array:
        ``"[Ljava.lang.String;"`` for ``tuple[str, ...]``, ``"[I"`` for
        ``tuple[int, ...]``, and ``"[Ljava.lang.Integer;"`` with
        ``int | None`` items. Where the values of a type are
        several Java types, as an ``int`` is an ``int``, ``long``, or
        ``BigInteger`` by its size and a ``list`` any Java collection, the
        result is ``None``.

        Args:
            tp: A type or type expression, such as ``Order | None``.

        Returns:
            The Java class name, or ``None``.

        Raises:
            TypeError: If ``tp`` is a class with no Java form under this
                codec.
        """
        return self._name_of(_read(tp))

    def _name_of(self, node: _Node) -> str | None:
        """Return the Java class a node's values always encode as, as
        ``java_name`` does."""
        if isinstance(node, _TagNode):
            # A registered type keeps its own form, whatever the tag says.
            inner = node.inner
            if isinstance(inner, _ClassNode) and self._registered_name(inner.cls):
                return self._name_of(inner)
            return node.tag.java
        if isinstance(node, _ArrayNode):
            depth, cls, name = _component(node.item)
            # As the encoder names the component: a registration first.
            if cls is not None:
                name = self._registered_name(cls) or name or self._class_name(cls)
            # A component without a class is named; _class_name raises otherwise.
            assert name is not None
            # As Class.getName names arrays: [I, [Ljava.lang.String;, [[I.
            if not name.startswith("["):
                name = _PRIMITIVE_CODES.get(name, f"L{name};")
            return "[" * (depth + 1) + name
        if isinstance(node, _UnionNode):
            members = [m for m in node.members if not isinstance(m, _NoneNode)]
            if len(members) != 1:
                return None
            # The one other member is None: a union holds at least two.
            name = self._name_of(members[0])
            return _BOXES.get(name, name)
        if isinstance(node, _OtherNode) or node.bare is None:
            raise TypeError(f"{node.bare!r} is not a type")
        if isinstance(node, (_TupleNode, _NoneNode)):
            # Several Java types, unless a codec registers a converter.
            return self._registered_name(
                tuple if isinstance(node, _TupleNode) else type(None)
            )
        if isinstance(node, (_ItemsNode, _MapNode)) and (
            node.cls in _CONTAINERS or node.cls in _MAPPINGS
        ):
            # Any Java collection or map, as for list and dict.
            return self._registered_name(node.cls)
        cls = getattr(node, "cls", None)
        if cls is None:
            # Any value, or a reference back.
            return None
        # With type arguments, only its own declaration or registration
        # names a class.
        if node.bare is cls or _declaration(cls) or self._registered_name(cls):
            return self._class_name(cls)
        return None

    def _class_name(self, tp: type) -> str | None:
        """Return the Java class a class's values always encode as."""
        registered = self._registered_name(tp)
        if registered is not None:
            return registered
        declared = _declaration(tp)
        if declared is not None:
            return declared.name
        found, name = _builtin_name(tp)
        if found:
            return name
        raise TypeError(f"{tp.__qualname__} has no Java class name; {self._advice(tp)}")

    def _entry(self, cls: type, declared: _Declaration) -> object:
        """Return the entry that encodes and decodes ``cls`` as ``declared``
        says, for ``_publish``."""
        name, naming = declared.name, declared.field_naming
        if issubclass(cls, enum.Enum):
            return self._enum_entry(name, cls)
        if _is_named_tuple(cls):
            fields = _tuple_fields(cls)
            hints = _field_hints(cls, fields, declared.namespace)
            specs = _specs(fields, naming, hints, declared.namespace)
            return self._tuple_entry(name, cls, specs)
        fields, post_init = _fields(cls)
        hints = _field_hints(cls, fields, declared.namespace)
        specs = _specs(fields, naming, hints, declared.namespace)
        return self._class_entry(name, cls, specs, _instance_new(cls), post_init)

    def _declared(self, cls: type) -> object:
        """Return the entry any codec encodes a declared class with, and
        decodes it with where an annotation names it.

        The extension calls this the first time any codec needs the entry.
        It is cached on the declaration, not in a registry, so it does not
        register the class name for ``Any`` positions, and it is freed with
        the class.
        """
        # The encoder calls this only for a class with its own declaration.
        declared = vars(cls)[_DECLARATION]
        declared.entry = self._entry(cls, declared)
        return declared.entry

    def _advice(self, cls: type) -> str | None:
        """Return how to give ``cls`` a Java class, for an error, or ``None``
        when it maps to Java types of its own.

        The extension calls this when a value or annotation has no form.
        """
        if _is_record(cls):
            return "declare it with @hessian2.java_class or register it"
        if cls is HessianObject or _builtin_name(cls)[0]:
            return None
        return "register a Converter for it"

    def _hint(self, tp: Any) -> _Hint:
        """Compile the encoding hint for an annotation; the extension caches it."""
        if isinstance(tp, _Scoped):
            return _Hint(_plan(tp.annotation, tp.namespace))
        return _Hint(_plan(tp))

    def _type(self, tp: Any) -> _Type:
        """Compile the decoding type for an annotation; the extension caches it.

        ``None`` means no annotation, as in ``dumps_many(types=)``; the
        annotation for ``None`` itself is ``type(None)``.
        """
        if isinstance(tp, _Scoped):
            return _Type(_type_plan(tp.annotation, tp.namespace))
        return _Type(None if tp is None else _type_plan(tp))


_default = Codec()

# Bound methods of a codec without registered classes; no Python frame per call.
dumps = _default.dumps
loads = _default.loads
dumps_many = _default.dumps_many
as_object = _default.as_object
loads_many = _default.loads_many
reader = _default.reader
java_name = _default.java_name
