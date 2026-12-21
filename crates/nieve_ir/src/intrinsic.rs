//! Compiler hook identities and the execution paths that support them.

/// Where a declared intrinsic is implemented.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IntrinsicImplementation {
    /// A deterministic operation implemented in the VM's value dispatcher.
    Value,
    /// Shared arithmetic or control flow lowered directly to instructions.
    Lowered,
    /// An operation invoking compiler services.
    Compiler,
    /// An operation currently available only during runtime execution.
    Runtime,
    /// A hook consumed by semantic analysis.
    Semantic,
    /// A declared hook whose execution has yet to be implemented.
    Unimplemented,
}

macro_rules! intrinsic_registry {
    ($($name:literal $(| $alias:literal)* => $variant:ident, $implementation:ident;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Intrinsic {
            $($variant,)*
        }

        impl Intrinsic {
            pub const NAMES: &[&str] = &[$($name, $($alias,)*)*];

            pub fn lookup(hook: &str) -> Option<Self> {
                match hook {
                    $($name $(| $alias)* => Some(Self::$variant),)*
                    _ => None,
                }
            }

            pub fn hook(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)*
                }
            }

            pub fn implementation(self) -> IntrinsicImplementation {
                match self {
                    $(Self::$variant => IntrinsicImplementation::$implementation,)*
                }
            }

            pub fn from_hook(hook: &str) -> Option<Self> {
                let intrinsic = Self::lookup(hook)?;
                matches!(
                    intrinsic.implementation(),
                    IntrinsicImplementation::Value | IntrinsicImplementation::Lowered
                        | IntrinsicImplementation::Compiler
                ).then_some(intrinsic)
            }
        }
    };
}

intrinsic_registry! {
    "bool.equals" => EqualBool, Value;
    "bool.hash" => BoolHash, Unimplemented;
    "bytes.concat" => BytesConcat, Unimplemented;
    "bytes.decode_utf8" => BytesDecodeUtf8, Unimplemented;
    "bytes.equals" => BytesEquals, Unimplemented;
    "bytes.from_base64" => BytesFromBase64, Value;
    "bytes.from_elements" => BytesFromElements, Unimplemented;
    "bytes.from_hex" => BytesFromHex, Value;
    "bytes.hash" => BytesHash, Unimplemented;
    "bytes.is_base64" => BytesIsBase64, Value;
    "bytes.is_hex" => BytesIsHex, Value;
    "bytes.less_than" => BytesLessThan, Unimplemented;
    "bytes.slice" => BytesSlice, Unimplemented;
    "char.digit_value" => CharDigitValue, Unimplemented;
    "char.equals" => CharEquals, Unimplemented;
    "char.from_scalar" => CharFromScalar, Unimplemented;
    "char.hash" => CharHash, Unimplemented;
    "char.is_alphabetic" => CharIsAlphabetic, Value;
    "char.is_ascii" => CharIsAscii, Value;
    "char.is_numeric" => CharIsNumeric, Value;
    "char.is_whitespace" => CharIsWhitespace, Value;
    "char.less_than" => CharLessThan, Unimplemented;
    "char.lower" => CharLower, Value;
    "char.scalar" => CharScalar, Value;
    "char.upper" => CharUpper, Value;
    "char.utf8_length" => CharUtf8Length, Unimplemented;
    "collection.clear" => CollectionClear, Unimplemented;
    "collection.concat" => CollectionConcat, Unimplemented;
    "collection.contains" => CollectionContains, Unimplemented;
    "collection.from_elements" => CollectionFromElements, Unimplemented;
    "collection.from_entries" => CollectionFromEntries, Unimplemented;
    "collection.get" => CollectionGet, Unimplemented;
    "collection.get_or_insert" => CollectionGetOrInsert, Unimplemented;
    "collection.insert" => CollectionInsert, Unimplemented;
    "collection.iterator" => CollectionIterator, Unimplemented;
    "collection.map_insert" => CollectionMapInsert, Unimplemented;
    "collection.map_remove" => CollectionMapRemove, Unimplemented;
    "collection.next" => CollectionNext, Unimplemented;
    "collection.pop" => CollectionPop, Unimplemented;
    "collection.pop_back" => CollectionPopBack, Unimplemented;
    "collection.pop_front" => CollectionPopFront, Unimplemented;
    "collection.push" => CollectionPush, Unimplemented;
    "collection.push_back" => CollectionPushBack, Unimplemented;
    "collection.push_front" => CollectionPushFront, Unimplemented;
    "collection.remove_at" => CollectionRemoveAt, Unimplemented;
    "collection.set_insert" => CollectionSetInsert, Unimplemented;
    "collection.set_remove" => CollectionSetRemove, Unimplemented;
    "collection.size" => CollectionSize, Unimplemented;
    "context.provide" => ContextProvide, Unimplemented;
    "context.provide_one" => ContextProvideOne, Unimplemented;
    "contract.is" => ContractIs, Semantic;
    "contract.negated" => ContractNegated, Semantic;
    "control.is" => TypeTest, Compiler;
    "control.not" => Not, Value;
    "control.throw" | "control.throw_report" => Throw, Compiler;
    "control.try" => ControlTry, Runtime;
    "control.try_report" => ControlTryReport, Runtime;
    "derive.memberwise" => DeriveMemberwise, Semantic;
    "float64.add" => AddFloat64, Lowered;
    "float64.divide" => DivideFloat64, Lowered;
    "float64.equals" => EqualFloat64, Lowered;
    "float64.less_than" => LessFloat64, Lowered;
    "float64.multiply" => MultiplyFloat64, Lowered;
    "float64.subtract" => SubtractFloat64, Lowered;
    "format.ends_line" => EndsLine, Value;
    "format.float32" => FormatFloat32, Value;
    "format.float32_places" => FormatFloat32Places, Value;
    "format.float64" => FormatFloat64, Value;
    "format.float64_places" => FormatFloat64Places, Value;
    "format.integer" => FormatInteger, Value;
    "format.is_positional" => IsPositional, Value;
    "format.markdown_escape" => MarkdownEscape, Value;
    "format.pad" => FormatPad, Value;
    "format.quote_bytes" => QuoteBytes, Value;
    "format.quote_char" => QuoteChar, Value;
    "format.quote_string" => QuoteString, Value;
    "format.radix" => FormatRadix, Value;
    "grapheme.is_single" => GraphemeIsSingle, Value;
    "grapheme.of" => GraphemeOfOptional, Unimplemented;
    "grapheme.of_checked" => GraphemeOf, Value;
    "grapheme.scalars" => GraphemeScalars, Unimplemented;
    "grapheme.string" => GraphemeString, Value;
    "int64.add" => AddInt64, Lowered;
    "int64.checked_add" => CheckedAddInt64, Lowered;
    "int64.checked_multiply" => CheckedMultiplyInt64, Lowered;
    "int64.checked_subtract" => CheckedSubtractInt64, Lowered;
    "int64.divide" => DivideInt64, Lowered;
    "int64.equals" => EqualInt64, Lowered;
    "int64.hash" => Int64Hash, Unimplemented;
    "int64.less_than" => LessInt64, Lowered;
    "int64.multiply" => MultiplyInt64, Lowered;
    "int64.subtract" => SubtractInt64, Lowered;
    "int64.wrapping_add" => WrappingAddInt64, Lowered;
    "int64.wrapping_multiply" => WrappingMultiplyInt64, Lowered;
    "int64.wrapping_subtract" => WrappingSubtractInt64, Lowered;
    "literal.decode_bytes" => DecodeBytes, Compiler;
    "literal.decode_char" => DecodeChar, Compiler;
    "literal.decode_text" => DecodeText, Compiler;
    "literal.float32_value" => Float32Value, Compiler;
    "literal.float64_value" => Float64Value, Compiler;
    "literal.integer_fits" => IntegerFits, Compiler;
    "literal.integer_value" => IntegerValue, Compiler;
    "markdown.plain" => MarkdownPlain, Unimplemented;
    "option.is_none" => OptionIsNone, Runtime;
    "option.is_some" => OptionIsSome, Runtime;
    "option.map" => OptionMap, Unimplemented;
    "option.or_throw" => OptionOrThrow, Runtime;
    "option.unwrap_or" => OptionUnwrapOr, Runtime;
    "reflect.attributes" => ReflectAttributes, Compiler;
    "reflect.field_attributes" => ReflectFieldAttributes, Unimplemented;
    "reflect.fields" => ReflectFields, Compiler;
    "reflect.get" => ReflectGet, Compiler;
    "reflect.is_variant" => ReflectIsVariant, Compiler;
    "reflect.items_with" => ReflectItemsWith, Compiler;
    "reflect.type_name" => ReflectTypeName, Unimplemented;
    "reflect.variants" => ReflectVariants, Compiler;
    "report.attach" => ReportAttach, Runtime;
    "report.attach_opaque" => ReportAttachOpaque, Runtime;
    "report.change_context" => ReportChangeContext, Runtime;
    "report.error" => ReportError, Runtime;
    "report.new" => ReportNew, Runtime;
    "resource.find" => FindResource, Compiler;
    "resource.module" => ModuleCodeObject, Compiler;
    "resource.read" => ReadResource, Compiler;
    "result.map" => ResultMap, Unimplemented;
    "result.map_err" => ResultMapErr, Runtime;
    "result.or_throw" => ResultOrThrow, Runtime;
    "result.or_throw_report" => ResultOrThrowReport, Runtime;
    "result.unwrap_or" => ResultUnwrapOr, Runtime;
    "string.byte_count" => StringByteCount, Value;
    "string.bytes" => StringBytes, Unimplemented;
    "string.char_count" => StringCharCount, Value;
    "string.chars" => StringChars, Unimplemented;
    "string.concat" => Concatenate, Value;
    "string.contains" => StringContains, Value;
    "string.end_index" => StringEndIndex, Unimplemented;
    "string.ends_with" => StringEndsWith, Value;
    "string.equals" => EqualString, Value;
    "string.find" => StringFind, Unimplemented;
    "string.find_last" => StringFindLast, Unimplemented;
    "string.grapheme_count" => StringGraphemeCount, Value;
    "string.graphemes" => StringGraphemes, Unimplemented;
    "string.hash" => StringHash, Unimplemented;
    "string.is_empty" => StringIsEmpty, Value;
    "string.less_than" => LessString, Value;
    "string.lines" => StringLines, Value;
    "string.lower" => StringLower, Value;
    "string.normalize" => StringNormalize, Unimplemented;
    "string.replace" => StringReplace, Unimplemented;
    "string.slice" => StringSlice, Unimplemented;
    "string.split" => StringSplit, Value;
    "string.start_index" => StringStartIndex, Unimplemented;
    "string.starts_with" => StringStartsWith, Value;
    "string.trim" => StringTrim, Value;
    "string.trim_end" => StringTrimEnd, Unimplemented;
    "string.trim_start" => StringTrimStart, Unimplemented;
    "string.upper" => StringUpper, Value;
    "string_builder.append" => BuilderAppend, Value;
    "string_builder.append_char" => BuilderAppendChar, Value;
    "string_builder.build" => BuilderBuild, Value;
    "string_builder.byte_count" => BuilderByteCount, Value;
    "string_builder.clear" => BuilderClear, Value;
    "string_builder.is_empty" => BuilderIsEmpty, Value;
    "string_builder.new" => BuilderNew, Value;
    "string_index.equals" => StringIndexEquals, Unimplemented;
    "string_index.less_than" => StringIndexLessThan, Unimplemented;
    "test.assert" => TestAssert, Runtime;
    "test.assert_eq" => TestAssertEq, Runtime;
    "test.assert_ne" => TestAssertNe, Runtime;
    "test.check" => TestCheck, Runtime;
    "test.check_eq" => TestCheckEq, Runtime;
    "test.check_ne" => TestCheckNe, Runtime;
    "test.expect_throws" => TestExpectThrows, Runtime;
    "test.fail" => TestFail, Runtime;
    "type.convert" => TypeConvert, Unimplemented;
    "type.narrow" => TypeNarrow, Unimplemented;
    "type.widen" => Widen, Lowered;
    "uint64.add" => AddUInt64, Lowered;
    "uint64.divide" => DivideUInt64, Lowered;
    "uint64.equals" => EqualUInt64, Lowered;
    "uint64.hash_mix" => Uint64HashMix, Unimplemented;
    "uint64.less_than" => LessUInt64, Lowered;
    "uint64.multiply" => MultiplyUInt64, Lowered;
    "uint64.subtract" => SubtractUInt64, Lowered;
    "uint8.add" => AddUInt8, Lowered;
    "uint8.divide" => DivideUInt8, Lowered;
    "uint8.equals" => EqualUInt8, Lowered;
    "uint8.less_than" => LessUInt8, Lowered;
    "uint8.multiply" => MultiplyUInt8, Lowered;
    "uint8.subtract" => SubtractUInt8, Lowered;
}
