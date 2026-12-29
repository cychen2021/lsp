use std::io::{self, Write};

use rhai_rowan::{
    ast::{AstNode, ExprParen, Path},
    syntax::{SyntaxElement, SyntaxKind},
};

use crate::{algorithm::Formatter, util::ScopedStatic};

impl<S: Write> Formatter<S> {
    pub(crate) fn fmt_path(&mut self, path: Path) -> io::Result<()> {
        let mut first = true;

        // The first part can be in parentheses.
        if let Some(paren) = path.syntax().children().find_map(ExprParen::cast) {
            self.fmt_expr_paren(paren)?;
            first = false;
        }

        let segments = path
            .syntax()
            .children_with_tokens()
            .filter_map(SyntaxElement::into_token)
            .filter(|t| t.kind() == SyntaxKind::IDENT);

        for segment in segments {
            if !first {
                self.word("::")?;
            }
            first = false;

            self.word(segment.static_text())?;
        }
        Ok(())
    }
}
