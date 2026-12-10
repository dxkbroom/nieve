// External scanner for Nieve string, char and byte literals.
//
// The scanner keeps a stack of open literals so the parser can resume inside a literal after an
// incremental edit, and so an interpolation can nest whole expressions, other literals included,
// inside a literal. Each frame is one byte: the literal kind. Raw strings, chars and bytes are
// scanned as whole tokens and never push a frame.
//
// Validation (escape lists, margins, control characters) is not done here. The scanner only finds
// where a literal ends; `semantic::literals` in the analysis crate decodes and reports.

#include "tree_sitter/parser.h"

#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

enum TokenType {
  STRING_START,
  BYTE_STRING_START,
  STRING_CONTENT,
  ESCAPE_SEQUENCE,
  STRING_END,
  RAW_STRING,
  RAW_BYTE_STRING,
  CHAR,
  BYTE,
  INTERPOLATION_START,
  ERROR_SENTINEL,
};

enum Frame {
  FRAME_PLAIN = 1,
  FRAME_MULTILINE = 2,
  FRAME_BYTES = 3,
};

#define MAX_DEPTH 255

typedef struct {
  uint8_t depth;
  uint8_t frames[MAX_DEPTH];
} Scanner;

static inline void advance(TSLexer *lexer) { lexer->advance(lexer, false); }

static inline bool at_line_end(TSLexer *lexer) {
  return lexer->eof(lexer) || lexer->lookahead == '\n' || lexer->lookahead == '\r';
}

static inline bool is_hex(int32_t c) {
  return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
}

void *tree_sitter_nieve_external_scanner_create(void) { return calloc(1, sizeof(Scanner)); }

void tree_sitter_nieve_external_scanner_destroy(void *payload) { free(payload); }

unsigned tree_sitter_nieve_external_scanner_serialize(void *payload, char *buffer) {
  Scanner *scanner = (Scanner *)payload;
  unsigned depth = scanner->depth;
  if (depth + 1 > TREE_SITTER_SERIALIZATION_BUFFER_SIZE) {
    depth = TREE_SITTER_SERIALIZATION_BUFFER_SIZE - 1;
  }
  buffer[0] = (char)depth;
  memcpy(buffer + 1, scanner->frames, depth);
  return depth + 1;
}

void tree_sitter_nieve_external_scanner_deserialize(void *payload, const char *buffer,
                                                    unsigned length) {
  Scanner *scanner = (Scanner *)payload;
  scanner->depth = 0;
  if (length == 0) {
    return;
  }
  unsigned depth = (uint8_t)buffer[0];
  if (depth > length - 1) {
    depth = length - 1;
  }
  if (depth > MAX_DEPTH) {
    depth = MAX_DEPTH;
  }
  memcpy(scanner->frames, buffer + 1, depth);
  scanner->depth = (uint8_t)depth;
}

static void push(Scanner *scanner, uint8_t frame) {
  if (scanner->depth < MAX_DEPTH) {
    scanner->frames[scanner->depth++] = frame;
  }
}

static void pop(Scanner *scanner) {
  if (scanner->depth > 0) {
    scanner->depth--;
  }
}

// Consume one escape after its backslash. The decoder validates it; this only keeps the token
// boundaries sensible: `\u{...}` and `\xHH` are one escape each, and in a multiline literal a
// backslash before a line break takes the line break with it.
static void scan_escape_body(TSLexer *lexer, bool multiline) {
  if (lexer->eof(lexer)) {
    return;
  }
  int32_t c = lexer->lookahead;
  if (c == '\r' || c == '\n') {
    if (multiline) {
      advance(lexer);
      if (c == '\r' && lexer->lookahead == '\n') {
        advance(lexer);
      }
    }
    return;
  }
  advance(lexer);
  if (c == 'u' && lexer->lookahead == '{') {
    advance(lexer);
    while (is_hex(lexer->lookahead)) {
      advance(lexer);
    }
    if (lexer->lookahead == '}') {
      advance(lexer);
    }
  } else if (c == 'x') {
    for (int i = 0; i < 2 && is_hex(lexer->lookahead); i++) {
      advance(lexer);
    }
  }
}

// The rest of a char or byte literal after its opening quote. Stops after the closing quote or at
// the end of the line, which leaves an unterminated literal for the decoder to report.
static void scan_char_body(TSLexer *lexer) {
  while (!at_line_end(lexer)) {
    int32_t c = lexer->lookahead;
    advance(lexer);
    if (c == '\'') {
      return;
    }
    if (c == '\\' && !at_line_end(lexer)) {
      advance(lexer);
    }
  }
}

static bool closing_hashes(TSLexer *lexer, unsigned hashes) {
  unsigned seen = 0;
  while (seen < hashes && lexer->lookahead == '#') {
    advance(lexer);
    seen++;
  }
  return seen == hashes;
}

// A raw literal after its prefix and hashes, with the lexer on the opening quote.
static void scan_raw_body(TSLexer *lexer, unsigned hashes, bool allow_multiline) {
  advance(lexer);
  bool multiline = false;
  if (allow_multiline && lexer->lookahead == '"') {
    advance(lexer);
    if (lexer->lookahead == '"') {
      advance(lexer);
      multiline = true;
    } else if (closing_hashes(lexer, hashes)) {
      // `r""` or `r#""#`: an empty raw string.
      lexer->mark_end(lexer);
      return;
    }
  }
  for (;;) {
    if (lexer->eof(lexer) || (!multiline && at_line_end(lexer))) {
      lexer->mark_end(lexer);
      return;
    }
    if (lexer->lookahead != '"') {
      advance(lexer);
      continue;
    }
    advance(lexer);
    if (multiline) {
      unsigned quotes = 1;
      while (quotes < 3 && lexer->lookahead == '"') {
        advance(lexer);
        quotes++;
      }
      if (quotes < 3) {
        continue;
      }
    }
    if (closing_hashes(lexer, hashes)) {
      lexer->mark_end(lexer);
      return;
    }
  }
}

static bool finish(TSLexer *lexer, enum TokenType symbol) {
  lexer->result_symbol = symbol;
  return true;
}

static bool scan_content(Scanner *scanner, TSLexer *lexer, const bool *valid_symbols) {
  uint8_t frame = scanner->frames[scanner->depth - 1];
  bool multiline = frame == FRAME_MULTILINE;

  if (lexer->lookahead == '\\') {
    advance(lexer);
    if (lexer->lookahead == '(' && frame != FRAME_BYTES && valid_symbols[INTERPOLATION_START]) {
      advance(lexer);
      lexer->mark_end(lexer);
      return finish(lexer, INTERPOLATION_START);
    }
    scan_escape_body(lexer, multiline);
    lexer->mark_end(lexer);
    return finish(lexer, ESCAPE_SEQUENCE);
  }

  bool has_content = false;
  if (multiline) {
    for (;;) {
      if (lexer->eof(lexer) || lexer->lookahead == '\\') {
        break;
      }
      if (lexer->lookahead != '"') {
        advance(lexer);
        has_content = true;
        continue;
      }
      lexer->mark_end(lexer);
      advance(lexer);
      if (lexer->lookahead == '"') {
        advance(lexer);
        if (lexer->lookahead == '"') {
          advance(lexer);
          if (has_content) {
            return finish(lexer, STRING_CONTENT);
          }
          lexer->mark_end(lexer);
          pop(scanner);
          return finish(lexer, STRING_END);
        }
      }
      has_content = true;
    }
    lexer->mark_end(lexer);
    if (has_content) {
      return finish(lexer, STRING_CONTENT);
    }
    // End of file inside a multiline literal: a zero-width end the decoder reports.
    pop(scanner);
    return finish(lexer, STRING_END);
  }

  while (!at_line_end(lexer) && lexer->lookahead != '"' && lexer->lookahead != '\\') {
    advance(lexer);
    has_content = true;
  }
  lexer->mark_end(lexer);
  if (has_content) {
    return finish(lexer, STRING_CONTENT);
  }
  if (lexer->lookahead == '"') {
    advance(lexer);
    lexer->mark_end(lexer);
  }
  // Otherwise the line ended first: a zero-width end the decoder reports as unterminated.
  pop(scanner);
  return finish(lexer, STRING_END);
}

static bool scan_raw_prefixed(TSLexer *lexer, enum TokenType symbol, bool allow_multiline) {
  unsigned hashes = 0;
  while (lexer->lookahead == '#') {
    advance(lexer);
    hashes++;
  }
  if (lexer->lookahead != '"') {
    return false;
  }
  scan_raw_body(lexer, hashes, allow_multiline);
  return finish(lexer, symbol);
}

bool tree_sitter_nieve_external_scanner_scan(void *payload, TSLexer *lexer,
                                             const bool *valid_symbols) {
  Scanner *scanner = (Scanner *)payload;

  // Error recovery marks every symbol valid; leave that to the internal lexer.
  if (valid_symbols[ERROR_SENTINEL]) {
    return false;
  }

  if (scanner->depth > 0 && (valid_symbols[STRING_CONTENT] || valid_symbols[STRING_END])) {
    return scan_content(scanner, lexer, valid_symbols);
  }

  if (!(valid_symbols[STRING_START] || valid_symbols[BYTE_STRING_START] ||
        valid_symbols[RAW_STRING] || valid_symbols[RAW_BYTE_STRING] || valid_symbols[CHAR] ||
        valid_symbols[BYTE])) {
    return false;
  }

  while (lexer->lookahead == ' ' || lexer->lookahead == '\t' || lexer->lookahead == '\n' ||
         lexer->lookahead == '\r' || lexer->lookahead == '\f' || lexer->lookahead == '\v') {
    lexer->advance(lexer, true);
  }

  switch (lexer->lookahead) {
  case '"':
    if (!valid_symbols[STRING_START]) {
      return false;
    }
    advance(lexer);
    lexer->mark_end(lexer);
    if (lexer->lookahead == '"') {
      advance(lexer);
      if (lexer->lookahead == '"') {
        advance(lexer);
        lexer->mark_end(lexer);
        push(scanner, FRAME_MULTILINE);
        return finish(lexer, STRING_START);
      }
    }
    push(scanner, FRAME_PLAIN);
    return finish(lexer, STRING_START);
  case '\'':
    if (!valid_symbols[CHAR]) {
      return false;
    }
    advance(lexer);
    scan_char_body(lexer);
    lexer->mark_end(lexer);
    return finish(lexer, CHAR);
  case 'r':
    if (!valid_symbols[RAW_STRING]) {
      return false;
    }
    advance(lexer);
    return scan_raw_prefixed(lexer, RAW_STRING, true);
  case 'b':
    advance(lexer);
    if (lexer->lookahead == '"' && valid_symbols[BYTE_STRING_START]) {
      advance(lexer);
      lexer->mark_end(lexer);
      push(scanner, FRAME_BYTES);
      return finish(lexer, BYTE_STRING_START);
    }
    if (lexer->lookahead == '\'' && valid_symbols[BYTE]) {
      advance(lexer);
      scan_char_body(lexer);
      lexer->mark_end(lexer);
      return finish(lexer, BYTE);
    }
    if (lexer->lookahead == 'r' && valid_symbols[RAW_BYTE_STRING]) {
      advance(lexer);
      return scan_raw_prefixed(lexer, RAW_BYTE_STRING, false);
    }
    return false;
  default:
    return false;
  }
}
