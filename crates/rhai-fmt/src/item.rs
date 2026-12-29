use std::io::{self, Write};

use rhai_rowan::{
    ast::{AstNode, Item, Stmt},
    syntax::{SyntaxElement, SyntaxKind},
};

use crate::{algorithm::Formatter, util::ScopedStatic};

impl<S: Write> Formatter<S> {
    pub(crate) fn fmt_stmt(&mut self, stmt: Stmt) -> io::Result<()> {
        if let Some(item) = stmt.item() {
            self.fmt_item(item)?;
        }
        Ok(())
    }

    pub(crate) fn fmt_item(&mut self, item: Item) -> io::Result<()> {
        let syntax = item.syntax();
        if self.verbatim.contains(&syntax.text_range()) {
            let mut tokens = syntax
                .descendants_with_tokens()
                .filter_map(SyntaxElement::into_token)
                .collect::<Vec<_>>();

            // Whitespace after the item might also be part of it, but it is added separately.
            while tokens
                .last()
                .map_or(false, |t| t.kind() == SyntaxKind::WHITESPACE)
            {
                tokens.pop();
            }

            for token in tokens {
                self.word(token.static_text())?;
            }
            return Ok(());
        }

        self.cbox(0);

        for doc in item.docs() {
            self.fmt_doc(doc)?;
        }

        if let Some(expr) = item.expr() {
            self.fmt_expr(expr)?;
        }

        self.end();

        Ok(())
    }

    pub(crate) fn fmt_doc(&mut self, doc: rhai_rowan::ast::Doc) -> Result<(), io::Error> {
        let syntax = doc.syntax();
        if let Some(t) = doc.token() {
            self.word(t.static_text().trim_end())?;
            self.comment_same_line_after(&syntax)?;
            self.standalone_comments_after(&syntax, false)?;
            self.hardbreak();
        };
        Ok(())
    }
}
