//! Checks that every number in a serialisable value is finite, so that JSON
//! (which would silently write `null`) is never given an infinity or NaN.

use serde::ser::{self, Serialize, Serializer};
use std::fmt;

/// True when no `f32` or `f64` anywhere inside `value` is infinite or NaN.
pub(crate) fn all_finite<T: Serialize + ?Sized>(value: &T) -> bool {
    value.serialize(Check).is_ok()
}

#[derive(Debug)]
struct Bad;

impl fmt::Display for Bad {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("non-finite number")
    }
}

impl std::error::Error for Bad {}

impl ser::Error for Bad {
    fn custom<T: fmt::Display>(_: T) -> Self {
        Bad
    }
}

struct Check;

macro_rules! accept {
    ($($name:ident: $t:ty),*) => {
        $(fn $name(self, _: $t) -> Result<(), Bad> { Ok(()) })*
    };
}

impl Serializer for Check {
    type Ok = ();
    type Error = Bad;
    type SerializeSeq = Check;
    type SerializeTuple = Check;
    type SerializeTupleStruct = Check;
    type SerializeTupleVariant = Check;
    type SerializeMap = Check;
    type SerializeStruct = Check;
    type SerializeStructVariant = Check;

    accept!(serialize_bool: bool, serialize_i8: i8, serialize_i16: i16, serialize_i32: i32, serialize_i64: i64,
        serialize_u8: u8, serialize_u16: u16, serialize_u32: u32, serialize_u64: u64, serialize_char: char,
        serialize_str: &str, serialize_bytes: &[u8], serialize_unit_struct: &'static str);

    fn serialize_f32(self, v: f32) -> Result<(), Bad> {
        self.serialize_f64(f64::from(v))
    }
    fn serialize_f64(self, v: f64) -> Result<(), Bad> {
        if v.is_finite() {
            Ok(())
        } else {
            Err(Bad)
        }
    }
    fn serialize_none(self) -> Result<(), Bad> {
        Ok(())
    }
    fn serialize_some<T: Serialize + ?Sized>(self, v: &T) -> Result<(), Bad> {
        v.serialize(self)
    }
    fn serialize_unit(self) -> Result<(), Bad> {
        Ok(())
    }
    fn serialize_unit_variant(self, _: &'static str, _: u32, _: &'static str) -> Result<(), Bad> {
        Ok(())
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        v: &T,
    ) -> Result<(), Bad> {
        v.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        v: &T,
    ) -> Result<(), Bad> {
        v.serialize(self)
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Check, Bad> {
        Ok(Check)
    }
    fn serialize_tuple(self, _: usize) -> Result<Check, Bad> {
        Ok(Check)
    }
    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Check, Bad> {
        Ok(Check)
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Check, Bad> {
        Ok(Check)
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Check, Bad> {
        Ok(Check)
    }
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Check, Bad> {
        Ok(Check)
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Check, Bad> {
        Ok(Check)
    }
}

macro_rules! compound {
    ($trait:ident, $method:ident) => {
        impl ser::$trait for Check {
            type Ok = ();
            type Error = Bad;
            fn $method<T: Serialize + ?Sized>(&mut self, v: &T) -> Result<(), Bad> {
                v.serialize(Check)
            }
            fn end(self) -> Result<(), Bad> {
                Ok(())
            }
        }
    };
}

macro_rules! fields {
    ($trait:ident) => {
        impl ser::$trait for Check {
            type Ok = ();
            type Error = Bad;
            fn serialize_field<T: Serialize + ?Sized>(
                &mut self,
                _: &'static str,
                v: &T,
            ) -> Result<(), Bad> {
                v.serialize(Check)
            }
            fn end(self) -> Result<(), Bad> {
                Ok(())
            }
        }
    };
}

compound!(SerializeSeq, serialize_element);
compound!(SerializeTuple, serialize_element);
compound!(SerializeTupleStruct, serialize_field);
compound!(SerializeTupleVariant, serialize_field);
fields!(SerializeStruct);
fields!(SerializeStructVariant);

impl ser::SerializeMap for Check {
    type Ok = ();
    type Error = Bad;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, k: &T) -> Result<(), Bad> {
        k.serialize(Check)
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, v: &T) -> Result<(), Bad> {
        v.serialize(Check)
    }
    fn end(self) -> Result<(), Bad> {
        Ok(())
    }
}
