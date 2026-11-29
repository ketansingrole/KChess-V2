//! A serde [`Serializer`] into [`J`]: a typed argument written straight into the value its check
//! reads, with no JSON between. It writes what `J::from(&serde_json::to_value(x)?)` reads, field
//! for field (the tests compare the two), so a typed call and the same call by name are checked
//! alike.

use serde::Serialize;
use serde::ser::{self, Impossible};

use super::{Error, J};

/// `value` as a `J`, as it would read after a trip through JSON: integers and floats are numbers,
/// a float JSON cannot carry (NaN, the infinities) is `null`, a map's later entry under a key
/// it already has replaces the earlier one in its place.
pub fn to_j<T: Serialize + ?Sized>(value: &T) -> Result<J, Error> {
    value.serialize(ToJ)
}

impl ser::Error for Error {
    fn custom<T: std::fmt::Display>(msg: T) -> Self {
        Error {
            path: Vec::new(),
            message: msg.to_string(),
        }
    }
}

fn error(message: &str) -> Error {
    Error {
        path: Vec::new(),
        message: message.to_owned(),
    }
}

/// What `serde_json` names a `RawValue` as it writes one.
const RAW_VALUE: &str = "$serde_json::private::RawValue";

/// A float as JSON keeps it: `null` when it is not finite.
fn float(n: f64) -> J {
    if n.is_finite() { J::Num(n) } else { J::Null }
}

/// Sets `key` in `fields`: in the place it already has, else at the end.
fn insert(fields: &mut Vec<(String, J)>, key: String, value: J) {
    match fields.iter_mut().find(|(k, _)| *k == key) {
        Some((_, old)) => *old = value,
        None => fields.push((key, value)),
    }
}

struct ToJ;

impl ser::Serializer for ToJ {
    type Ok = J;
    type Error = Error;
    type SerializeSeq = Items;
    type SerializeTuple = Items;
    type SerializeTupleStruct = Items;
    type SerializeTupleVariant = Variant<Items>;
    type SerializeMap = Fields;
    type SerializeStruct = Fields;
    type SerializeStructVariant = Variant<Fields>;

    fn serialize_bool(self, v: bool) -> Result<J, Error> {
        Ok(J::Bool(v))
    }
    fn serialize_i8(self, v: i8) -> Result<J, Error> {
        self.serialize_i64(v.into())
    }
    fn serialize_i16(self, v: i16) -> Result<J, Error> {
        self.serialize_i64(v.into())
    }
    fn serialize_i32(self, v: i32) -> Result<J, Error> {
        self.serialize_i64(v.into())
    }
    fn serialize_i64(self, v: i64) -> Result<J, Error> {
        Ok(J::Num(v as f64))
    }
    fn serialize_i128(self, v: i128) -> Result<J, Error> {
        if let Ok(v) = u64::try_from(v) {
            self.serialize_u64(v)
        } else if let Ok(v) = i64::try_from(v) {
            self.serialize_i64(v)
        } else {
            Err(error("number out of range"))
        }
    }
    fn serialize_u8(self, v: u8) -> Result<J, Error> {
        self.serialize_u64(v.into())
    }
    fn serialize_u16(self, v: u16) -> Result<J, Error> {
        self.serialize_u64(v.into())
    }
    fn serialize_u32(self, v: u32) -> Result<J, Error> {
        self.serialize_u64(v.into())
    }
    fn serialize_u64(self, v: u64) -> Result<J, Error> {
        Ok(J::Num(v as f64))
    }
    fn serialize_u128(self, v: u128) -> Result<J, Error> {
        u64::try_from(v)
            .map_err(|_| error("number out of range"))
            .and_then(|v| self.serialize_u64(v))
    }
    fn serialize_f32(self, v: f32) -> Result<J, Error> {
        Ok(float(v.into()))
    }
    fn serialize_f64(self, v: f64) -> Result<J, Error> {
        Ok(float(v))
    }
    fn serialize_char(self, v: char) -> Result<J, Error> {
        Ok(J::Str(v.to_string()))
    }
    fn serialize_str(self, v: &str) -> Result<J, Error> {
        Ok(J::Str(v.to_owned()))
    }
    fn serialize_bytes(self, v: &[u8]) -> Result<J, Error> {
        Ok(J::Arr(v.iter().map(|&b| J::Num(b.into())).collect()))
    }
    fn serialize_none(self) -> Result<J, Error> {
        Ok(J::Null)
    }
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<J, Error> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<J, Error> {
        Ok(J::Null)
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<J, Error> {
        Ok(J::Null)
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
    ) -> Result<J, Error> {
        Ok(J::Str(variant.to_owned()))
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        value: &T,
    ) -> Result<J, Error> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<J, Error> {
        Ok(J::Obj(vec![(variant.to_owned(), to_j(value)?)]))
    }
    fn serialize_seq(self, len: Option<usize>) -> Result<Items, Error> {
        Ok(Items(Vec::with_capacity(len.unwrap_or(0))))
    }
    fn serialize_tuple(self, len: usize) -> Result<Items, Error> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_struct(self, _: &'static str, len: usize) -> Result<Items, Error> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Variant<Items>, Error> {
        Ok(Variant {
            name: variant,
            inner: Items(Vec::with_capacity(len)),
        })
    }
    fn serialize_map(self, len: Option<usize>) -> Result<Fields, Error> {
        Ok(Fields {
            fields: Vec::with_capacity(len.unwrap_or(0)),
            key: None,
            raw: false,
        })
    }
    fn serialize_struct(self, name: &'static str, len: usize) -> Result<Fields, Error> {
        let mut fields = self.serialize_map(Some(len))?;
        fields.raw = name == RAW_VALUE;
        Ok(fields)
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Variant<Fields>, Error> {
        Ok(Variant {
            name: variant,
            inner: self.serialize_map(None)?,
        })
    }
}

struct Items(Vec<J>);

impl Items {
    fn push<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        self.0.push(to_j(value)?);
        Ok(())
    }
}

impl ser::SerializeSeq for Items {
    type Ok = J;
    type Error = Error;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        self.push(value)
    }
    fn end(self) -> Result<J, Error> {
        Ok(J::Arr(self.0))
    }
}

impl ser::SerializeTuple for Items {
    type Ok = J;
    type Error = Error;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        self.push(value)
    }
    fn end(self) -> Result<J, Error> {
        Ok(J::Arr(self.0))
    }
}

impl ser::SerializeTupleStruct for Items {
    type Ok = J;
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        self.push(value)
    }
    fn end(self) -> Result<J, Error> {
        Ok(J::Arr(self.0))
    }
}

struct Fields {
    fields: Vec<(String, J)>,
    /// The key whose value comes next.
    key: Option<String>,
    /// A `RawValue`: its one field is JSON text, read as the value.
    raw: bool,
}

impl Fields {
    fn set<T: Serialize + ?Sized>(&mut self, key: String, value: &T) -> Result<(), Error> {
        insert(&mut self.fields, key, to_j(value)?);
        Ok(())
    }

    fn done(self) -> Result<J, Error> {
        if self.raw {
            let text = self
                .fields
                .into_iter()
                .next()
                .and_then(|(_, text)| match text {
                    J::Str(text) => Some(text),
                    _ => None,
                });
            let value: serde_json::Value = text
                .as_deref()
                .map(serde_json::from_str)
                .transpose()
                .map_err(|cause| error(&cause.to_string()))?
                .ok_or_else(|| error("invalid raw value"))?;
            return Ok(J::from(&value));
        }
        Ok(J::Obj(self.fields))
    }
}

impl ser::SerializeMap for Fields {
    type Ok = J;
    type Error = Error;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), Error> {
        self.key = Some(key.serialize(Key)?);
        Ok(())
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        let key = self
            .key
            .take()
            .ok_or_else(|| error("a map's value came before its key"))?;
        self.set(key, value)
    }
    fn end(self) -> Result<J, Error> {
        self.done()
    }
}

impl ser::SerializeStruct for Fields {
    type Ok = J;
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Error> {
        self.set(key.to_owned(), value)
    }
    fn end(self) -> Result<J, Error> {
        self.done()
    }
}

/// An enum variant with content: an object of one field, the variant's name.
struct Variant<T> {
    name: &'static str,
    inner: T,
}

impl Variant<Items> {
    fn done(self) -> Result<J, Error> {
        Ok(J::Obj(vec![(self.name.to_owned(), J::Arr(self.inner.0))]))
    }
}

impl ser::SerializeTupleVariant for Variant<Items> {
    type Ok = J;
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        self.inner.push(value)
    }
    fn end(self) -> Result<J, Error> {
        self.done()
    }
}

impl ser::SerializeStructVariant for Variant<Fields> {
    type Ok = J;
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Error> {
        self.inner.set(key.to_owned(), value)
    }
    fn end(self) -> Result<J, Error> {
        Ok(J::Obj(vec![(self.name.to_owned(), self.inner.done()?)]))
    }
}

/// A map's key, as JSON writes one: a string, a number or a bool written as text.
struct Key;

fn key_must_be_a_string() -> Error {
    error("key must be a string")
}

/// A float key as JSON writes it: finite, printed as `serde_json` prints it.
fn float_key(n: impl Serialize + Copy, finite: bool) -> Result<String, Error> {
    if !finite {
        return Err(error("float key must be finite"));
    }
    match serde_json::to_value(n).map_err(|cause| error(&cause.to_string()))? {
        serde_json::Value::Number(n) => Ok(n.to_string()),
        _ => Err(error("float key must be finite")),
    }
}

impl ser::Serializer for Key {
    type Ok = String;
    type Error = Error;
    type SerializeSeq = Impossible<String, Error>;
    type SerializeTuple = Impossible<String, Error>;
    type SerializeTupleStruct = Impossible<String, Error>;
    type SerializeTupleVariant = Impossible<String, Error>;
    type SerializeMap = Impossible<String, Error>;
    type SerializeStruct = Impossible<String, Error>;
    type SerializeStructVariant = Impossible<String, Error>;

    fn serialize_bool(self, v: bool) -> Result<String, Error> {
        Ok(v.to_string())
    }
    fn serialize_i8(self, v: i8) -> Result<String, Error> {
        Ok(v.to_string())
    }
    fn serialize_i16(self, v: i16) -> Result<String, Error> {
        Ok(v.to_string())
    }
    fn serialize_i32(self, v: i32) -> Result<String, Error> {
        Ok(v.to_string())
    }
    fn serialize_i64(self, v: i64) -> Result<String, Error> {
        Ok(v.to_string())
    }
    fn serialize_i128(self, v: i128) -> Result<String, Error> {
        Ok(v.to_string())
    }
    fn serialize_u8(self, v: u8) -> Result<String, Error> {
        Ok(v.to_string())
    }
    fn serialize_u16(self, v: u16) -> Result<String, Error> {
        Ok(v.to_string())
    }
    fn serialize_u32(self, v: u32) -> Result<String, Error> {
        Ok(v.to_string())
    }
    fn serialize_u64(self, v: u64) -> Result<String, Error> {
        Ok(v.to_string())
    }
    fn serialize_u128(self, v: u128) -> Result<String, Error> {
        Ok(v.to_string())
    }
    fn serialize_f32(self, v: f32) -> Result<String, Error> {
        float_key(v, v.is_finite())
    }
    fn serialize_f64(self, v: f64) -> Result<String, Error> {
        float_key(v, v.is_finite())
    }
    fn serialize_char(self, v: char) -> Result<String, Error> {
        Ok(v.to_string())
    }
    fn serialize_str(self, v: &str) -> Result<String, Error> {
        Ok(v.to_owned())
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<String, Error> {
        Err(key_must_be_a_string())
    }
    fn serialize_none(self) -> Result<String, Error> {
        Err(key_must_be_a_string())
    }
    fn serialize_some<T: Serialize + ?Sized>(self, _: &T) -> Result<String, Error> {
        Err(key_must_be_a_string())
    }
    fn serialize_unit(self) -> Result<String, Error> {
        Err(key_must_be_a_string())
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<String, Error> {
        Err(key_must_be_a_string())
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
    ) -> Result<String, Error> {
        Ok(variant.to_owned())
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        value: &T,
    ) -> Result<String, Error> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &T,
    ) -> Result<String, Error> {
        Err(key_must_be_a_string())
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, Error> {
        Err(key_must_be_a_string())
    }
    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, Error> {
        Err(key_must_be_a_string())
    }
    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, Error> {
        Err(key_must_be_a_string())
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, Error> {
        Err(key_must_be_a_string())
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, Error> {
        Err(key_must_be_a_string())
    }
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self::SerializeStruct, Error> {
        Err(key_must_be_a_string())
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, Error> {
        Err(key_must_be_a_string())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use serde::Serialize;
    use serde_json::json;

    use super::*;

    /// What a trip through JSON makes of `value`.
    fn via_json<T: Serialize>(value: &T) -> J {
        J::from(&serde_json::to_value(value).expect("JSON"))
    }

    fn same<T: Serialize>(value: T) {
        assert_eq!(to_j(&value).expect("J"), via_json(&value));
    }

    #[derive(Serialize, Debug)]
    enum Shape {
        Unit,
        New(u8),
        Pair(i32, String),
        Named { a: Option<f64>, b: Vec<bool> },
    }

    #[derive(Serialize, Debug)]
    #[serde(rename_all = "camelCase", tag = "kind")]
    enum Tagged {
        One { some_field: u32 },
        Two,
    }

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Inner {
        first_name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        skipped: Option<u8>,
        #[serde(flatten)]
        rest: BTreeMap<String, serde_json::Value>,
    }

    #[derive(Serialize, Debug)]
    struct Unit;

    #[derive(Serialize, Debug)]
    struct Wrapped(String);

    /// Every shape serde writes reads as a trip through JSON reads it: numbers, floats JSON cannot
    /// carry, keys of every kind, enums in every representation, flattened and skipped fields.
    #[test]
    fn a_value_written_as_j_reads_as_its_json() {
        same(true);
        same(-5_i8);
        same(u64::MAX);
        same(i64::MIN);
        same(9_007_199_254_740_993_u64);
        same(1.5_f32);
        same(0.1_f32);
        same(f64::NAN);
        same(f64::INFINITY);
        same(-0.0_f64);
        same('x');
        same("text");
        same(serde_bytes_like());
        same(None::<u8>);
        same(Some(3));
        same(());
        same(Unit);
        same(Wrapped("w".into()));
        same((1, "two", 3.0));
        same(vec![
            Shape::Unit,
            Shape::New(1),
            Shape::Pair(-2, "p".into()),
        ]);
        same(Shape::Named {
            a: Some(f64::NAN),
            b: vec![true, false],
        });
        same(Tagged::One { some_field: 7 });
        same(Tagged::Two);
        same(BTreeMap::from([(2, "b"), (1, "a")]));
        same(BTreeMap::from([(true, 1), (false, 0)]));
        same(BTreeMap::from([('c', 1)]));
        same(HashMap::from([(Wrapped("k".into()).0, 1)]));
        same(Inner {
            first_name: "Ann".into(),
            skipped: None,
            rest: BTreeMap::from([("extra".into(), json!({"z": 1, "a": [null, 2.5]}))]),
        });
        same(json!({"b": 1, "a": {"nested": [1, "x", null, true]}, "c": 1e300}));
    }

    fn serde_bytes_like() -> Vec<u8> {
        vec![0, 1, 255]
    }

    /// `value` written as JSON writes it, or refused where JSON refuses it.
    fn alike<T: Serialize + std::fmt::Debug>(value: T) {
        match serde_json::to_value(&value) {
            Ok(json) => assert_eq!(to_j(&value).expect("J"), J::from(&json), "{value:?}"),
            Err(_) => assert!(to_j(&value).is_err(), "{value:?} should be refused"),
        }
    }

    /// A map of one entry whose key is `self.0`, for keys no `BTreeMap` can hold.
    #[derive(Debug)]
    struct OneKey<K>(K);

    impl<K: Serialize> Serialize for OneKey<K> {
        fn serialize<S: ser::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            use ser::SerializeMap;
            let mut map = s.serialize_map(Some(1))?;
            map.serialize_entry(&self.0, &1)?;
            map.end()
        }
    }

    /// Bytes as serde writes them on their own (`Vec<u8>` is written as a list).
    #[derive(Debug)]
    struct Bytes(&'static [u8]);

    impl Serialize for Bytes {
        fn serialize<S: ser::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            s.serialize_bytes(self.0)
        }
    }

    #[derive(Serialize, Debug)]
    struct Pair(u8, String);

    #[derive(Serialize, Debug)]
    enum Name {
        Plain,
    }

    /// Every number width, bytes and a tuple struct read as their JSON does.
    #[test]
    fn every_width_and_tuple_reads_as_its_json() {
        alike(-300_i16);
        alike(-70_000_i32);
        alike(-5_i128);
        alike(200_u8);
        alike(60_000_u16);
        alike(4_000_000_000_u32);
        alike(5_u128);
        alike(2.25_f64);
        alike(Bytes(&[0, 7, 255]));
        alike(Pair(1, "p".into()));
    }

    /// A key of every kind serde writes is kept where JSON keeps it, as JSON prints it, and refused
    /// where JSON refuses it.
    #[test]
    fn every_kind_of_key_is_kept_or_refused_as_json_does() {
        alike(OneKey(-1_i8));
        alike(OneKey(-2_i16));
        alike(OneKey(-3_i32));
        alike(OneKey(-4_i64));
        alike(OneKey(-5_i128));
        alike(OneKey(6_u8));
        alike(OneKey(7_u16));
        alike(OneKey(8_u32));
        alike(OneKey(9_u64));
        alike(OneKey(10_u128));
        alike(OneKey(1.5_f32));
        alike(OneKey(0.1_f64));
        alike(OneKey(true));
        alike(OneKey('k'));
        alike(OneKey(Name::Plain));
        alike(OneKey(Wrapped("w".into())));
        // JSON refuses these keys.
        alike(OneKey(f64::NAN));
        alike(OneKey(f32::INFINITY));
        alike(OneKey(Bytes(&[1])));
        alike(OneKey(None::<u8>));
        alike(OneKey(Some(1)));
        alike(OneKey(()));
        alike(OneKey(Unit));
        alike(OneKey(Tagged::Two));
        alike(OneKey(Shape::New(1)));
        alike(OneKey(vec![1]));
        alike(OneKey((1, 2)));
        alike(OneKey(Pair(1, "p".into())));
        alike(OneKey(Shape::Pair(1, "p".into())));
        alike(OneKey(BTreeMap::from([(1, 2)])));
        alike(OneKey(Shape::Named {
            a: None,
            b: Vec::new(),
        }));
    }

    /// A value's own error, and a map that gives a value before its key, are refused.
    #[test]
    fn a_failing_value_is_refused() {
        struct Fails;
        impl Serialize for Fails {
            fn serialize<S: ser::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
                Err(<S::Error as ser::Error>::custom("cannot be written"))
            }
        }
        assert_eq!(
            to_j(&Fails).expect_err("refused").to_string(),
            "cannot be written"
        );
        struct ValueFirst;
        impl Serialize for ValueFirst {
            fn serialize<S: ser::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                use ser::SerializeMap;
                let mut map = s.serialize_map(None)?;
                map.serialize_value(&1)?;
                map.end()
            }
        }
        assert!(to_j(&ValueFirst).is_err());
    }

    /// A key a map gives twice keeps its first place and its last value, as a JSON object does.
    #[test]
    fn a_repeated_key_keeps_its_place_and_its_last_value() {
        struct Twice;
        impl Serialize for Twice {
            fn serialize<S: ser::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                use ser::SerializeMap;
                let mut map = s.serialize_map(None)?;
                map.serialize_entry("a", &1)?;
                map.serialize_entry("b", &2)?;
                map.serialize_entry("a", &3)?;
                map.end()
            }
        }
        same(Twice);
        assert_eq!(
            to_j(&Twice).expect("J"),
            J::Obj(vec![("a".into(), J::Num(3.0)), ("b".into(), J::Num(2.0))])
        );
    }

    /// What JSON refuses to write is refused here too.
    #[test]
    fn a_value_json_cannot_write_is_refused() {
        assert!(serde_json::to_value(BTreeMap::from([(vec![1], 1)])).is_err());
        assert!(to_j(&BTreeMap::from([(vec![1], 1)])).is_err());
        assert!(to_j(&u128::MAX).is_err());
        assert!(to_j(&i128::MIN).is_err());
    }
}
