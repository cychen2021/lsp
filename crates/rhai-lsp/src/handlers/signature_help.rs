use crate::{
    utils::{documentation_for, fn_signature},
    world::World,
};
use lsp_async_stub::{
    rpc,
    util::{LspExt, Position},
    Context, Params,
};
use lsp_types::{
    Documentation, MarkupContent, MarkupKind, ParameterInformation, ParameterLabel, SignatureHelp,
    SignatureHelpParams, SignatureInformation,
};
use rhai_common::{environment::Environment, util::Normalize};
use rhai_hir::{symbol::SymbolKind, Hir, Symbol};
use rhai_rowan::{
    syntax::{SyntaxKind, SyntaxNode},
    TextSize,
};

#[tracing::instrument(skip_all)]
pub(crate) async fn signature_help<E: Environment>(
    context: Context<World<E>>,
    params: Params<SignatureHelpParams>,
) -> Result<Option<SignatureHelp>, rpc::Error> {
    let p = params.required()?.text_document_position_params;
    let uri = p.text_document.uri;

    let workspaces = context.workspaces.read().await;
    let ws = workspaces.by_document(&uri);
    let doc = ws.document(&uri)?;

    let offset = match doc.mapper.offset(Position::from_lsp(p.position)) {
        Some(o) => o,
        None => return Ok(None),
    };

    let source = match ws.hir.source_of(&uri.normalize()) {
        Some(s) => s,
        None => return Ok(None),
    };

    let (call, active_parameter) = match find_call(&doc.parse.clone_syntax(), offset) {
        Some(c) => c,
        None => return Ok(None),
    };

    let callee = ws.hir.symbols().find_map(|(_, data)| match &data.kind {
        SymbolKind::Call(c)
            if data.source.is(source) && data.text_range() == Some(call.text_range()) =>
        {
            c.lhs
        }
        _ => None,
    });

    Ok(callee.and_then(|callee| signatures(&ws.hir, callee, active_parameter)))
}

/// Find the innermost call where the cursor is between the parentheses,
/// and the index of the argument.
fn find_call(root: &SyntaxNode, offset: TextSize) -> Option<(SyntaxNode, usize)> {
    let token = root.token_at_offset(offset).left_biased()?;

    for node in token.parent_ancestors() {
        match node.kind() {
            // Statements inside of closures are not arguments.
            SyntaxKind::EXPR_BLOCK | SyntaxKind::EXPR_FN => return None,
            SyntaxKind::ARG_LIST => {}
            _ => continue,
        }

        let tokens = || {
            node.children_with_tokens()
                .filter_map(rhai_rowan::syntax::SyntaxElement::into_token)
        };

        let is_inside = tokens()
            .find(|t| t.kind() == SyntaxKind::PUNCT_PAREN_START)
            .map_or(false, |t| t.text_range().end() <= offset)
            && tokens()
                .find(|t| t.kind() == SyntaxKind::PUNCT_PAREN_END)
                .map_or(true, |t| offset <= t.text_range().start());

        if is_inside {
            let index = tokens()
                .filter(|t| t.kind() == SyntaxKind::PUNCT_COMMA && t.text_range().end() <= offset)
                .count();

            return Some((node.parent()?, index));
        }
    }

    None
}

fn signatures(hir: &Hir, callee: Symbol, active_parameter: usize) -> Option<SignatureHelp> {
    let (reference, is_method) = match &hir[callee].kind {
        SymbolKind::Binary(b) if b.is_field_access() => (b.rhs?, true),
        SymbolKind::Path(p) => (*p.segments.last()?, false),
        _ => (callee, false),
    };

    let functions = match &hir[reference].kind {
        SymbolKind::Ref(r) if !r.candidates.is_empty() => r.candidates.clone(),
        SymbolKind::Ref(r) => r
            .target
            .and_then(|t| t.as_symbol().copied())
            .into_iter()
            .filter(|&s| hir[s].kind.is_fn())
            .collect(),
        _ => Vec::new(),
    };

    #[allow(clippy::cast_possible_truncation)]
    let active_parameter = active_parameter as u32;

    if functions.is_empty() {
        // It might be a closure.
        let ty = hir[callee].ty;
        let f = hir[ty].kind.as_fn()?;
        let params = f
            .params
            .iter()
            .map(|(name, ty)| ParameterInformation {
                label: ParameterLabel::Simple(format!("{name}: {}", ty.fmt(hir))),
                documentation: None,
            })
            .collect();

        return Some(SignatureHelp {
            signatures: vec![SignatureInformation {
                label: ty.fmt(hir).to_string(),
                documentation: None,
                parameters: Some(params),
                active_parameter: None,
            }],
            active_signature: Some(0),
            active_parameter: Some(active_parameter),
        });
    }

    let signatures = functions
        .iter()
        .map(|&f| fn_signature(hir, f, is_method))
        .collect::<Vec<_>>();

    // The best match might not have enough parameters for the argument that is being written.
    let active_signature = signatures
        .iter()
        .position(|s| s.params.len() > active_parameter as usize)
        .unwrap_or(0);

    Some(SignatureHelp {
        signatures: signatures
            .into_iter()
            .zip(functions)
            .map(|(signature, function)| SignatureInformation {
                label: signature.label,
                documentation: Some(documentation_for(hir, function, false))
                    .filter(|docs| !docs.is_empty())
                    .map(|value| {
                        Documentation::MarkupContent(MarkupContent {
                            kind: MarkupKind::Markdown,
                            value,
                        })
                    }),
                parameters: Some(
                    signature
                        .params
                        .into_iter()
                        .map(|offsets| ParameterInformation {
                            label: ParameterLabel::LabelOffsets(offsets),
                            documentation: None,
                        })
                        .collect(),
                ),
                active_parameter: None,
            })
            .collect(),
        #[allow(clippy::cast_possible_truncation)]
        active_signature: Some(active_signature as u32),
        active_parameter: Some(active_parameter),
    })
}
