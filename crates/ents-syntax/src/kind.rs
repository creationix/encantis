//! The kinds of tokens and nodes of the syntax tree.

/// Every kind of token and node. Tokens come first, nodes after
/// `__FIRST_NODE`.
#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u16)]
pub enum SyntaxKind {
    // Trivia
    WHITESPACE = 0,
    LINE_COMMENT,
    BLOCK_COMMENT,
    SHEBANG,
    BOM,

    // Literals
    INT_NUMBER,
    FLOAT_NUMBER,
    STRING,
    HEX_STRING,
    BASE64_STRING,
    CODEPOINT,
    TEMPLATE_FULL,
    TEMPLATE_HEAD,
    TEMPLATE_MIDDLE,
    TEMPLATE_TAIL,

    // Names
    IDENT,
    TYPE_IDENT,
    UNDERSCORE,

    // Keywords
    IF_KW,
    ELIF_KW,
    ELSE_KW,
    WHILE_KW,
    FOR_KW,
    IN_KW,
    LOOP_KW,
    MATCH_KW,
    BREAK_KW,
    CONTINUE_KW,
    RETURN_KW,
    WHEN_KW,
    DEFER_KW,
    FUNC_KW,
    LET_KW,
    SET_KW,
    GLOBAL_KW,
    DATA_KW,
    DEF_KW,
    TYPE_KW,
    ENUM_KW,
    IMPORT_KW,
    EXPORT_KW,
    MEMORY_KW,
    INLINE_KW,
    MUT_KW,
    AS_KW,
    TRUE_KW,
    FALSE_KW,
    INT_KW,
    FLOAT_KW,
    SIZEOF_KW,
    COMPTIME_KW,

    // Punctuation
    L_PAREN,
    R_PAREN,
    L_BRACK,
    R_BRACK,
    L_BRACE,
    R_BRACE,
    COMMA,
    COLON,
    SEMI,
    DOT,
    DOT2,
    FAT_ARROW,
    THIN_ARROW,
    PLUS,
    MINUS,
    STAR,
    SLASH,
    PERCENT,
    AMP,
    PIPE,
    CARET,
    TILDE,
    BANG,
    LT,
    GT,
    EQ,
    EQ2,
    NEQ,
    LTEQ,
    GTEQ,
    SHL,
    SHR,
    ROTL,
    ROTR,
    AMP2,
    PIPE2,
    QUESTION,
    QUESTION2,
    HASH,
    PLUS_PIPE,
    MINUS_PIPE,
    STAR_PIPE,
    PLUS_EQ,
    MINUS_EQ,
    STAR_EQ,
    SLASH_EQ,
    PERCENT_EQ,
    AMP_EQ,
    PIPE_EQ,
    CARET_EQ,
    SHL_EQ,
    SHR_EQ,
    ROTL_EQ,
    ROTR_EQ,
    PLUS_PIPE_EQ,
    MINUS_PIPE_EQ,
    STAR_PIPE_EQ,

    /// What the lexer could not read
    ERROR_TOKEN,
    /// The end of the input; never in a tree
    EOF,

    __FIRST_NODE,

    // Nodes
    SOURCE_FILE,
    /// What the parser skipped to recover from a syntax error
    ERROR,

    // Declarations
    IMPORT_DECL,
    IMPORT_ITEM,
    EXPORT_DECL,
    FUNC_DECL,
    TYPE_FUNC_DECL,
    TYPE_DECL,
    ENUM_DECL,
    ENUM_VARIANT,
    DEF_DECL,
    DATA_DECL,
    GLOBAL_DECL,
    MEMORY_DECL,
    TEST_DECL,
    TEST_BODY,
    NAME,
    PARAM_LIST,
    PARAM,
    RET_TYPE,
    TYPE_ANNOT,
    BLOCK,
    ARROW_BODY,

    // Types
    PRIMITIVE_TYPE,
    NAMED_TYPE,
    RANGED_TYPE,
    POINTER_TYPE,
    MANY_POINTER_TYPE,
    SLICE_TYPE,
    OPTIONAL_TYPE,
    ARRAY_TYPE,
    ARRAY_DIMS,
    TUPLE_TYPE,
    FIELD,
    FUNC_TYPE,
    COMPTIME_TYPE,
    HOST_TYPE,
    TYPE_APPLY,
    TYPE_ARG,
    BOUNDARY_TYPE,

    // Statements
    LET_STMT,
    SET_STMT,
    ASSIGN_STMT,
    WHILE_STMT,
    FOR_STMT,
    FOR_BINDING,
    LOOP_STMT,
    RETURN_STMT,
    BREAK_STMT,
    CONTINUE_STMT,
    WHEN_CLAUSE,
    DEFER_STMT,
    ASSERT_STMT,
    EXPR_STMT,

    // Patterns
    IDENT_PAT,
    TUPLE_PAT,
    FIELD_PAT,
    MULTI_PAT,
    VARIANT_PAT,
    LITERAL_PAT,
    WILDCARD_PAT,

    // Expressions
    LITERAL,
    NAME_REF,
    TYPE_NAME_REF,
    PREFIX_EXPR,
    BIN_EXPR,
    CAST_EXPR,
    ANNOT_EXPR,
    CALL_EXPR,
    ARG_LIST,
    ARG,
    MEMBER_EXPR,
    INDEX_EXPR,
    RANGE_INDEX_EXPR,
    PAREN_EXPR,
    TUPLE_EXPR,
    ARRAY_EXPR,
    REPEAT_EXPR,
    IF_EXPR,
    ELIF_BRANCH,
    ELSE_BRANCH,
    LET_COND,
    MATCH_EXPR,
    MATCH_ARM,
    SIZEOF_EXPR,
    TEMPLATE_EXPR,
    /// A type written where an expression stands (a call's type argument)
    TYPE_EXPR,

    __LAST,
}

use SyntaxKind::*;

impl SyntaxKind {
    pub fn is_trivia(self) -> bool {
        matches!(self, WHITESPACE | LINE_COMMENT | BLOCK_COMMENT | SHEBANG | BOM)
    }

    pub fn is_token(self) -> bool {
        (self as u16) < (__FIRST_NODE as u16)
    }

    pub fn is_keyword(self) -> bool {
        (IF_KW as u16..=COMPTIME_KW as u16).contains(&(self as u16))
    }

    pub fn is_literal(self) -> bool {
        matches!(self, INT_NUMBER | FLOAT_NUMBER | STRING | HEX_STRING | BASE64_STRING | CODEPOINT | TRUE_KW | FALSE_KW)
    }

    /// The assignment operators, `=` and the compound ones
    pub fn is_assign_op(self) -> bool {
        matches!(
            self,
            EQ | PLUS_EQ
                | MINUS_EQ
                | STAR_EQ
                | SLASH_EQ
                | PERCENT_EQ
                | AMP_EQ
                | PIPE_EQ
                | CARET_EQ
                | SHL_EQ
                | SHR_EQ
                | ROTL_EQ
                | ROTR_EQ
                | PLUS_PIPE_EQ
                | MINUS_PIPE_EQ
                | STAR_PIPE_EQ
        )
    }

    /// The binary operator a compound assignment applies (`+=` is `+`)
    pub fn compound_op(self) -> Option<SyntaxKind> {
        Some(match self {
            PLUS_EQ => PLUS,
            MINUS_EQ => MINUS,
            STAR_EQ => STAR,
            SLASH_EQ => SLASH,
            PERCENT_EQ => PERCENT,
            AMP_EQ => AMP,
            PIPE_EQ => PIPE,
            CARET_EQ => CARET,
            SHL_EQ => SHL,
            SHR_EQ => SHR,
            ROTL_EQ => ROTL,
            ROTR_EQ => ROTR,
            PLUS_PIPE_EQ => PLUS_PIPE,
            MINUS_PIPE_EQ => MINUS_PIPE,
            STAR_PIPE_EQ => STAR_PIPE,
            _ => return None,
        })
    }

    /// How a token is written, for messages: `'}'`, `'func'`, `a name`
    pub fn describe(self) -> &'static str {
        match self {
            IDENT => "a name",
            TYPE_IDENT => "a type name",
            INT_NUMBER => "an integer",
            FLOAT_NUMBER => "a float",
            STRING | HEX_STRING | BASE64_STRING => "a string",
            CODEPOINT => "a codepoint",
            TEMPLATE_FULL | TEMPLATE_HEAD => "a template",
            TEMPLATE_MIDDLE | TEMPLATE_TAIL => "the rest of a template",
            EOF => "the end of the file",
            ERROR_TOKEN => "a character that is no token",
            _ => self.text().unwrap_or("a token"),
        }
    }

    /// The fixed text of a keyword or punctuation token
    pub fn text(self) -> Option<&'static str> {
        Some(match self {
            IF_KW => "'if'",
            ELIF_KW => "'elif'",
            ELSE_KW => "'else'",
            WHILE_KW => "'while'",
            FOR_KW => "'for'",
            IN_KW => "'in'",
            LOOP_KW => "'loop'",
            MATCH_KW => "'match'",
            BREAK_KW => "'break'",
            CONTINUE_KW => "'continue'",
            RETURN_KW => "'return'",
            WHEN_KW => "'when'",
            DEFER_KW => "'defer'",
            FUNC_KW => "'func'",
            LET_KW => "'let'",
            SET_KW => "'set'",
            GLOBAL_KW => "'global'",
            DATA_KW => "'data'",
            DEF_KW => "'def'",
            TYPE_KW => "'type'",
            ENUM_KW => "'enum'",
            IMPORT_KW => "'import'",
            EXPORT_KW => "'export'",
            MEMORY_KW => "'memory'",
            INLINE_KW => "'inline'",
            MUT_KW => "'mut'",
            AS_KW => "'as'",
            TRUE_KW => "'true'",
            FALSE_KW => "'false'",
            INT_KW => "'int'",
            FLOAT_KW => "'float'",
            SIZEOF_KW => "'sizeof'",
            COMPTIME_KW => "'comptime'",
            UNDERSCORE => "'_'",
            L_PAREN => "'('",
            R_PAREN => "')'",
            L_BRACK => "'['",
            R_BRACK => "']'",
            L_BRACE => "'{'",
            R_BRACE => "'}'",
            COMMA => "','",
            COLON => "':'",
            SEMI => "';'",
            DOT => "'.'",
            DOT2 => "'..'",
            FAT_ARROW => "'=>'",
            THIN_ARROW => "'->'",
            PLUS => "'+'",
            MINUS => "'-'",
            STAR => "'*'",
            SLASH => "'/'",
            PERCENT => "'%'",
            AMP => "'&'",
            PIPE => "'|'",
            CARET => "'^'",
            TILDE => "'~'",
            BANG => "'!'",
            LT => "'<'",
            GT => "'>'",
            EQ => "'='",
            EQ2 => "'=='",
            NEQ => "'!='",
            LTEQ => "'<='",
            GTEQ => "'>='",
            SHL => "'<<'",
            SHR => "'>>'",
            ROTL => "'<<<'",
            ROTR => "'>>>'",
            AMP2 => "'&&'",
            PIPE2 => "'||'",
            QUESTION => "'?'",
            QUESTION2 => "'??'",
            HASH => "'#'",
            PLUS_PIPE => "'+|'",
            MINUS_PIPE => "'-|'",
            STAR_PIPE => "'*|'",
            PLUS_EQ => "'+='",
            MINUS_EQ => "'-='",
            STAR_EQ => "'*='",
            SLASH_EQ => "'/='",
            PERCENT_EQ => "'%='",
            AMP_EQ => "'&='",
            PIPE_EQ => "'|='",
            CARET_EQ => "'^='",
            SHL_EQ => "'<<='",
            SHR_EQ => "'>>='",
            ROTL_EQ => "'<<<='",
            ROTR_EQ => "'>>>='",
            PLUS_PIPE_EQ => "'+|='",
            MINUS_PIPE_EQ => "'-|='",
            STAR_PIPE_EQ => "'*|='",
            _ => return None,
        })
    }

    /// The operator as it is written, without quotes: `+`, `<<<`
    pub fn op_text(self) -> &'static str {
        match self.text() {
            Some(t) if t.len() >= 2 => &t[1..t.len() - 1],
            _ => "?",
        }
    }

    fn from_raw(raw: u16) -> SyntaxKind {
        assert!(raw < __LAST as u16);
        // SAFETY: SyntaxKind is repr(u16) and its values are contiguous from
        // 0 to __LAST; raw is checked to be below __LAST.
        unsafe { std::mem::transmute::<u16, SyntaxKind>(raw) }
    }
}

/// The keyword a word is, if it is one
pub fn keyword(word: &str) -> Option<SyntaxKind> {
    Some(match word {
        "if" => IF_KW,
        "elif" => ELIF_KW,
        "else" => ELSE_KW,
        "while" => WHILE_KW,
        "for" => FOR_KW,
        "in" => IN_KW,
        "loop" => LOOP_KW,
        "match" => MATCH_KW,
        "break" => BREAK_KW,
        "continue" => CONTINUE_KW,
        "return" => RETURN_KW,
        "when" => WHEN_KW,
        "defer" => DEFER_KW,
        "func" => FUNC_KW,
        "let" => LET_KW,
        "set" => SET_KW,
        "global" => GLOBAL_KW,
        "data" => DATA_KW,
        "def" => DEF_KW,
        "type" => TYPE_KW,
        "enum" => ENUM_KW,
        "import" => IMPORT_KW,
        "export" => EXPORT_KW,
        "memory" => MEMORY_KW,
        "inline" => INLINE_KW,
        "mut" => MUT_KW,
        "as" => AS_KW,
        "true" => TRUE_KW,
        "false" => FALSE_KW,
        "int" => INT_KW,
        "float" => FLOAT_KW,
        "sizeof" => SIZEOF_KW,
        "comptime" => COMPTIME_KW,
        _ => return None,
    })
}

/// Whether a name is that of a primitive type (`u8`, `i32`, `f64`, `bool`)
pub fn is_primitive_type_name(word: &str) -> bool {
    matches!(
        word,
        "i8" | "i16" | "i32" | "i64" | "i128" | "i256" | "i512" | "u8" | "u16" | "u32" | "u64" | "u128" | "u256" | "u512" | "f32" | "f64" | "bool"
    )
}

/// Whether a name is that of an unsigned integer type, which may be ranged
pub fn is_unsigned_type_name(word: &str) -> bool {
    matches!(word, "u8" | "u16" | "u32" | "u64" | "u128" | "u256" | "u512")
}

/// The rowan language of Encantis trees
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lang {}

impl rowan::Language for Lang {
    type Kind = SyntaxKind;
    fn kind_from_raw(raw: rowan::SyntaxKind) -> SyntaxKind {
        SyntaxKind::from_raw(raw.0)
    }
    fn kind_to_raw(kind: SyntaxKind) -> rowan::SyntaxKind {
        rowan::SyntaxKind(kind as u16)
    }
}

impl From<SyntaxKind> for rowan::SyntaxKind {
    fn from(kind: SyntaxKind) -> Self {
        rowan::SyntaxKind(kind as u16)
    }
}

pub type SyntaxNode = rowan::SyntaxNode<Lang>;
pub type SyntaxToken = rowan::SyntaxToken<Lang>;
pub type SyntaxElement = rowan::SyntaxElement<Lang>;
