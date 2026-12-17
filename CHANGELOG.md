# Changelog

User-visible changes to hessian2 are recorded here.

## Unreleased

### Fixed

- Python: On free-threaded Python 3.14, threads decoding registered classes
  without `type=` no longer slow each other down.

### Changed

- Python: Decoding many maps that repeat short string keys, such as a list of
  maps, builds each key's `str` once per call.
- Python and Rust: Long ASCII strings read and write faster.
- Rust: `hessian2-core` depends on `simdutf8`, which `text::cesu8_to_utf8`
  validates with, several times as fast on long non-ASCII text.

## [0.3.1] - 2026-12-14

### Fixed

- Python: `Reader.load` no longer revisits every earlier object in the stream,
  so reading a long stream of objects stays linear.

## [0.3.0] - 2026-12-14

### Fixed

- Python: Out-of-range JDK values and unpaired surrogates in `BigDecimal` or
  `UUID` raise `DecodeError`; an enum map skips keys with them.
- Python: Free-threaded encoding of a dict another thread changes no longer
  raises `PanicException`; a changed set raises `EncodeError`.
- Python: Each class's annotations resolve where the class is written (its
  module, type parameters, and function), not in a caller's or subclass's names.
- Python: TypedDict generic bases, bare generic fields, and array type
  arguments decode as annotated; a string `TypeVar` bound means any value.
- Python: `Instant | LocalDateTime` is accepted and picks the tag by awareness.

### Changed

- Python, breaking: A back-reference must expect the type its value was first
  decoded as; contents are no longer walked, which could overflow the stack.
- Python, breaking: A class nested in a class body cannot name its sibling
  classes by bare name, as in Python; name them by their qualified name.
- Python, breaking: A converter's result for a generic class is checked by
  class only; the converter validates the plain fields it receives.
- Python: A non-type annotation, such as `[int]` or a string, raises
  `TypeError`; `LiteralString` decodes as `str`.
- Python: `Codec` cannot be subclassed; `java_name` returns `None` for
  abstract collections; `Reader.__module__` is `hessian2`.
- Rust, breaking: `ClassDef` fields are private (`name()`, `fields()`); negative
  indexes fail as `UnknownClass`, `UnknownType`, or `UnknownRef`.

## [0.2.1] - 2026-11-23

### Fixed

- Python: `Reader.load` keeps class decoding plans between calls; reading many
  classes one at a time was quadratic (16,000 took 75 ms, `loads_many` 6 ms).

## [0.2.0] - 2026-11-14

### Added

- Python: `@hessian2.java_class(name)` declares a class's Java name; every
  codec encodes declared classes without registration.
- Python: `Long`, `BigInteger`, `Instant`, `OffsetDateTime`, and
  `ZonedDateTime` annotations write an `int` or aware `datetime` as that type.
- Python: A list, set, or dict seen again under different tags is written
  again instead of as a reference.
- Python: `java_name` returns the Java class a type always encodes as: the
  primitive, such as `"double"`, or its box with `| None`.
- Python: `loads` and `loads_many` take `unknown_class=` to override the
  codec's setting for one call.
- Python: `loads(..., type=)` and `loads_many(..., types=)` decode values as
  annotations type them, as msgspec does; other values raise `DecodeError`.
- Python: Typed decoding builds the classes an annotation names without
  registration; base-class positions take registered subclasses.
- Python: A union picks its class by the Java class name.
- Python: Type arguments, as in `Result[Order]`, type the fields that use the
  class's parameters, including in recursive types such as `Node[int]`.
- Python: With `types=`, `loads_many` requires exactly that many values.
- Python: `Codec.reader(data)` returns a `Reader` that decodes one value per
  `load(type=...)`, sharing the stream's tables; `tell()` gives the offset.
- Python: `hessian2.Typed(value, annotation)` writes a value as annotated
  where no annotation applies, such as dict values and list items.
- Python: A `Typed` cannot hold another, and neither it nor `HessianObject`
  can have a converter.
- Python: Encoding, decoding, and `java_name` read annotations alike:
  `NewType` as its supertype, a `TypeVar` as its bound, generic TypedDicts.
- Python: `Codec.as_object` returns the `HessianObject` `dumps` writes for an
  object, one level deep, with `Typed` values where annotations matter.
- Python: `Date` and `LocalDateTime` annotations name a `datetime` position's
  Java type and reject the other kind, aware or naive; bytes are unchanged.
- Python: Decoding with a datetime annotation checks that the value is aware,
  or naive for `LocalDateTime`.
- Python: A map decodes as the one class its annotation names, filled by field
  name; the map's keys never choose the class.
- Python, breaking: Untyped map keys decode only when they cannot collide
  (`str`, `bytes`, `bool`, `None`, `float`, 64-bit `int`, dates, enums).
- Python, breaking: Other map keys, such as lists, `BigDecimal`, `UUID`, or
  objects, need an annotation such as `dict[UUID, str]`.
- Python, breaking: A back-reference is checked against its annotation once
  per stream, not again after application code runs or in a later `load`.
- Python: A Java enum position decodes a map by its `"name"` key; a
  `StrEnum` or `IntEnum` with no Java class name decodes from its value.
- Python, breaking: `tuple[X, ...]` annotations write Java arrays with the
  array's type name, such as `[string`; annotate `list[X]` for a `List`.
- Python: `tuple[int, ...]` items must fit a Java `int`; a registration for
  the items' type names the array, and `java_name` gives the array's class.
- Python: A `DecodeError` says where in the value it happened, such as
  ``- at `$.address.city` ``.

### Changed

- Python: A stream defines each class name and field list once, whoever
  writes it first, as Java writes one definition per class.
- Python, breaking: `Codec.register(cls, *, name=None, field_naming=...,
  replace=False)` replaces `register(class_name, cls)` and its decorator.
- Python, breaking: A registered class is trusted in positions that allow any
  value and in base-class positions; classes fields name need no registration.
- Python, breaking: Field naming is per class, camelCase by default
  (`field_naming=None` keeps Python names); `Codec`'s `field_naming` is gone.
- Python, breaking: Fields of registered and declared classes decode as
  annotated, with or without `type=`; mismatches raise `DecodeError`.
- Python, breaking: Undeclared fields and keys, and JDK value fields, decode
  as plain data: an object there is a `HessianObject`, never a registered class.
- Python, breaking: A `ValueError` or `TypeError` from application callbacks
  is raised as `DecodeError` or `EncodeError`, with the original as its cause.
- Python, breaking: Excess encoding depth raises `EncodeError` instead of
  `RecursionError`.

### Fixed

- Python: A dataclass or attrs subclass of `Exception` decodes instead of
  raising `TypeError: object.__new__(...) is not safe`.
- Python: Decoding nested objects uses about 1 KiB of stack per level, so the
  default `max_depth` of 256 fits a 512 KiB thread stack.

## [0.1.0] - 2026-11-12

### Added

- Python: Hessian 2.0 serialization through `dumps`, `loads`, `dumps_many`,
  and `loads_many`, on CPython 3.11–3.15 and free-threaded 3.14/3.15.
- Python: Per-Codec registration of dataclasses, attrs classes, named tuples,
  and enums, with camelCase naming, defaults, and ignored unknown fields.
- Python: `Converter` callbacks for other types, including Pydantic models;
  encoding calls `to_fields` once per object per stream.
- Python: Shared references and cycles through lists, dicts, dataclass/attrs
  instances, and `HessianObject`; named tuples reject cycles when encoding.
- Python: Built-in mappings for large integers, Decimal, UUID, datetime,
  date, time, and timedelta, with Java-compatible representations.
- Python: `HessianObject` for values without registered classes, unknown-class
  handling, explicit replacement, nesting limits, and typed public APIs.
- Rust: The `hessian2-core` crate provides a pull `Reader`, `Writer`, stream
  tables, and UTF-8/CESU-8 conversion that keeps unpaired surrogates.
