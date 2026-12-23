//! Translate analyzer parameter ranges to LSP's UTF-16 signature offsets.

use lsp_types::{
    ParameterInformation, ParameterLabel, Position, SignatureHelp, SignatureInformation, Uri,
};

use super::document;

pub(super) fn help(
    uri: &Uri,
    text: &str,
    position: Position,
    offsets: bool,
    opened: &crate::script::OpenSources<'_>,
    cache: Option<&crate::script::ProjectCache>,
) -> Option<SignatureHelp> {
    let path = super::uri::file_path(uri)?;
    let cursor = document::offset(text, position)?;
    let result = crate::script::signature_help(path.to_str()?, text, cursor, opened, cache)?;
    let signatures = result
        .signatures
        .into_iter()
        .map(|signature| information(signature, offsets))
        .collect();
    Some(SignatureHelp {
        signatures,
        active_signature: u32::try_from(result.active_signature).ok(),
        active_parameter: None,
    })
}

fn information(
    signature: yog_script_analyze::CallSignature,
    offsets: bool,
) -> SignatureInformation {
    let parameters = signature
        .parameters
        .into_iter()
        .map(|span| {
            let start = signature.label[..span.start as usize]
                .encode_utf16()
                .count() as u32;
            let end = signature.label[..span.end as usize].encode_utf16().count() as u32;
            ParameterInformation {
                label: if offsets {
                    ParameterLabel::LabelOffsets([start, end])
                } else {
                    ParameterLabel::Simple(
                        signature.label[span.start as usize..span.end as usize].into(),
                    )
                },
                documentation: None,
            }
        })
        .collect();
    SignatureInformation {
        label: signature.label,
        parameters: Some(parameters),
        active_parameter: signature
            .active_parameter
            .and_then(|index| u32::try_from(index).ok()),
        documentation: None,
    }
}
