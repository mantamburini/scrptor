//! Helpers over the Typst syntax tree: what is text, what is formatting, what is code.

use std::ops::Range;

use typst::syntax::{LinkedNode, Side, SyntaxKind};

/// Functions whose content is edited in place, as if it were plain text.
const INLINE_CALLS: &[&str] = &[
    "strong",
    "emph",
    "underline",
    "strike",
    "overline",
    "highlight",
    "smallcaps",
    "sub",
    "super",
    "text",
    "align",
    "par",
    "block",
    "box",
    "heading",
    "link",
];

/// Character formatting that can be toggled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Bold,
    Italic,
    Underline,
    Strike,
    Superscript,
    Subscript,
    Highlight,
    SmallCaps,
}

impl Style {
    /// Every style.
    pub const ALL: [Self; 8] = [
        Self::Bold,
        Self::Italic,
        Self::Underline,
        Self::Strike,
        Self::Superscript,
        Self::Subscript,
        Self::Highlight,
        Self::SmallCaps,
    ];

    /// The markup delimiter, if there is one.
    pub fn mark(self) -> Option<&'static str> {
        match self {
            Self::Bold => Some("*"),
            Self::Italic => Some("_"),
            _ => None,
        }
    }

    /// The function that applies the style.
    pub fn function(self) -> &'static str {
        match self {
            Self::Bold => "strong",
            Self::Italic => "emph",
            Self::Underline => "underline",
            Self::Strike => "strike",
            Self::Superscript => "super",
            Self::Subscript => "sub",
            Self::Highlight => "highlight",
            Self::SmallCaps => "smallcaps",
        }
    }

    /// The style applied by `node`, if any.
    pub fn of(node: &LinkedNode) -> Option<Self> {
        match node.kind() {
            SyntaxKind::Strong => Some(Self::Bold),
            SyntaxKind::Emph => Some(Self::Italic),
            SyntaxKind::FuncCall => {
                let name = call_name(node)?;
                Self::ALL.into_iter().find(|style| style.function() == name)
            }
            _ => None,
        }
    }
}

/// Whether a leaf stands for characters the user can see and edit.
pub fn is_textual(node: &LinkedNode) -> bool {
    node.parent_kind() != Some(SyntaxKind::Raw) && is_textual_kind(node.kind())
}

/// Like [`is_textual`], when the node is known not to be in raw text.
pub fn is_textual_kind(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::Text
            | SyntaxKind::Link
            | SyntaxKind::SmartQuote
            | SyntaxKind::Escape
            | SyntaxKind::Shorthand
    )
}

/// Whether the leaf is a heading or list marker.
pub fn is_marker(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::HeadingMarker
            | SyntaxKind::ListMarker
            | SyntaxKind::EnumMarker
            | SyntaxKind::TermMarker
    )
}

/// Whether the node is a block with its own marker.
pub fn is_marked_block(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::Heading | SyntaxKind::ListItem | SyntaxKind::EnumItem | SyntaxKind::TermItem
    )
}

/// The leaf that touches `pos` from the left.
pub fn before<'a>(root: &LinkedNode<'a>, pos: usize) -> Option<LinkedNode<'a>> {
    if pos == 0 {
        None
    } else {
        root.leaf_at(pos, Side::Before)
    }
}

/// The leaf that touches `pos` from the right.
pub fn after<'a>(root: &LinkedNode<'a>, pos: usize) -> Option<LinkedNode<'a>> {
    if pos >= root.range().end {
        None
    } else {
        root.leaf_at(pos, Side::After)
    }
}

/// The name of the function called by a `FuncCall`.
pub fn call_name(call: &LinkedNode) -> Option<String> {
    let callee = call.children().next()?;
    (callee.kind() == SyntaxKind::Ident).then(|| callee.leaf_text().to_string())
}

/// A formatting wrapper around editable content: `*..*`, `_.._` or `#fn(..)[..]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wrapper {
    /// Everything, including delimiters (and the `#`).
    pub outer: Range<usize>,
    /// The content only.
    pub inner: Range<usize>,
    /// The style, if it is one that can be toggled.
    pub style: Option<Style>,
}

/// Whether a content block has its closing bracket: in a file with an error it can be
/// missing.
pub fn is_closed(block: &LinkedNode) -> bool {
    let last = block.children().next_back();
    last.is_some_and(|l| l.kind() == SyntaxKind::RightBracket)
}

/// Interprets `node` as an inline wrapper.
pub fn wrapper(node: &LinkedNode) -> Option<Wrapper> {
    match node.kind() {
        SyntaxKind::Strong | SyntaxKind::Emph => {
            let range = node.range();
            let last = node.children().next_back()?;
            let closed = matches!(last.kind(), SyntaxKind::Star | SyntaxKind::Underscore);
            if !closed || range.len() < 2 {
                return None;
            }
            Some(Wrapper {
                inner: range.start + 1..range.end - 1,
                outer: range,
                style: Style::of(node),
            })
        }
        SyntaxKind::FuncCall => {
            if !INLINE_CALLS.contains(&call_name(node)?.as_str()) {
                return None;
            }
            let hash = node.prev_sibling_kind_hash()?;
            let args = node.children().next_back()?;
            let body = args.children().next_back()?;
            if body.kind() != SyntaxKind::ContentBlock || !is_closed(&body) {
                return None;
            }
            // Only one content block, otherwise the first would be unreachable.
            let blocks = args
                .children()
                .filter(|c| c.kind() == SyntaxKind::ContentBlock);
            if blocks.count() != 1 {
                return None;
            }
            Some(Wrapper {
                outer: hash..code_end(node),
                inner: body.range().start + 1..body.range().end - 1,
                style: Style::of(node),
            })
        }
        _ => None,
    }
}

/// Where an expression in the text ends, with the semicolon that may follow it: left
/// alone it would be one of the words.
pub fn code_end(node: &LinkedNode) -> usize {
    let end = node.range().end;
    let next = node.next_sibling();
    let semicolon = next.is_some_and(|n| n.kind() == SyntaxKind::Semicolon && n.offset() == end);
    end + usize::from(semicolon)
}

trait HashBefore {
    fn prev_sibling_kind_hash(&self) -> Option<usize>;
}

impl HashBefore for LinkedNode<'_> {
    /// Offset of the `#` that introduces this expression in markup.
    fn prev_sibling_kind_hash(&self) -> Option<usize> {
        let parent = self.parent()?;
        if parent.kind() != SyntaxKind::Markup {
            return None;
        }
        parent
            .children()
            .find(|c| c.kind() == SyntaxKind::Hash && c.range().end == self.offset())
            .map(|c| c.offset())
    }
}

/// The wrappers whose *content* contains `pos` (edges included), innermost first.
pub fn wrappers_at(root: &LinkedNode, pos: usize) -> Vec<Wrapper> {
    let mut found: Vec<Wrapper> = Vec::new();
    for leaf in [before(root, pos), after(root, pos)].into_iter().flatten() {
        let mut node = Some(leaf);
        while let Some(n) = node {
            if let Some(w) = wrapper(&n)
                && w.inner.start <= pos
                && pos <= w.inner.end
                && !found.contains(&w)
            {
                found.push(w);
            }
            // The formats around a note, a caption or a table are not those inside.
            if n.kind() == SyntaxKind::ContentBlock
                && n.offset() < pos
                && pos < n.range().end
                && n.parent()
                    .and_then(|args| args.parent())
                    .is_some_and(|call| wrapper(call).is_none())
            {
                break;
            }
            node = n.parent().cloned();
        }
    }
    found.sort_by_key(|w| w.outer.len());
    found
}

/// The formatting active at `pos`.
pub fn styles_at(root: &LinkedNode, pos: usize) -> Vec<Style> {
    wrappers_at(root, pos)
        .iter()
        .filter_map(|w| w.style)
        .collect()
}

/// The wrapper that opens (its content starts) exactly at `pos`.
pub fn opened_at(root: &LinkedNode, pos: usize) -> Option<Wrapper> {
    wrappers_at(root, pos)
        .into_iter()
        .find(|w| w.inner.start == pos)
}

/// The wrapper that closes (its content ends) exactly at `pos`.
pub fn closed_at(root: &LinkedNode, pos: usize) -> Option<Wrapper> {
    wrappers_at(root, pos)
        .into_iter()
        .find(|w| w.inner.end == pos)
}

/// The wrapper that begins exactly at `pos` (outside of it).
pub fn starting_at(root: &LinkedNode, pos: usize) -> Option<Wrapper> {
    let mut node = after(root, pos);
    if let Some(leaf) = &node
        && leaf.kind() == SyntaxKind::Hash
    {
        node = after(root, leaf.range().end);
    }
    while let Some(n) = node {
        if let Some(w) = wrapper(&n)
            && w.outer.start == pos
        {
            return Some(w);
        }
        node = n.parent().cloned();
    }
    None
}

/// The wrapper that ends exactly at `pos` (outside of it).
pub fn ending_at(root: &LinkedNode, pos: usize) -> Option<Wrapper> {
    let mut node = before(root, pos);
    if let Some(leaf) = &node
        && leaf.kind() == SyntaxKind::Semicolon
    {
        node = before(root, leaf.offset());
    }
    while let Some(n) = node {
        if let Some(w) = wrapper(&n)
            && w.outer.end == pos
        {
            return Some(w);
        }
        node = n.parent().cloned();
    }
    None
}

/// The whole code expression (with its `#`) that contains the leaf, if it is code.
///
/// Climbs to the outermost expression below the nearest markup.
pub fn code_around(leaf: &LinkedNode) -> Option<Range<usize>> {
    if leaf.kind() == SyntaxKind::Hash {
        let expr = leaf
            .parent()?
            .children()
            .find(|c| c.offset() == leaf.range().end)?;
        return Some(leaf.offset()..code_end(&expr));
    }
    let mut node = leaf.clone();
    loop {
        let parent = node.parent()?.clone();
        if parent.kind() == SyntaxKind::Markup {
            break;
        }
        node = parent;
    }
    if let Some(hash) = node.prev_sibling_kind_hash() {
        return Some(hash..code_end(&node));
    }
    matches!(
        node.kind(),
        SyntaxKind::Equation | SyntaxKind::Raw | SyntaxKind::Ref | SyntaxKind::Label
    )
    .then(|| node.range())
}

/// Whether the node is raw text of the document, and not of its code.
pub fn is_raw_text(node: &LinkedNode) -> bool {
    node.kind() == SyntaxKind::Raw
        && node
            .children()
            .next()
            .and_then(|first| code_around(&first))
            .is_some_and(|code| code == node.range())
}

/// Functions that always make a block of their own, never a part of a line.
const BLOCK_CALLS: &[&str] = &[
    "table",
    "grid",
    "figure",
    "image",
    "outline",
    "bibliography",
    "page",
    "pagebreak",
    "colbreak",
    "line",
];

/// Whether the expression is a table, a figure or another block with no text around.
pub fn is_block_call(node: &LinkedNode) -> bool {
    node.kind() == SyntaxKind::FuncCall
        && call_name(node).is_some_and(|name| {
            BLOCK_CALLS.contains(&name.as_str()) || (name == "quote" && has_argument(node, "block"))
        })
}

fn has_argument(call: &LinkedNode, name: &str) -> bool {
    call.children().next_back().is_some_and(|args| {
        args.children().any(|arg| {
            arg.kind() == SyntaxKind::Named
                && arg.children().next().is_some_and(|n| n.leaf_text() == name)
        })
    })
}

/// Whether a table, a figure or the like ends right before `pos`, its label included.
pub fn is_after_block(root: &LinkedNode, pos: usize) -> bool {
    let mut leaf = before(root, pos);
    while let Some(l) = &leaf
        && matches!(l.kind(), SyntaxKind::Label | SyntaxKind::Semicolon)
    {
        leaf = before(root, l.offset());
        if let Some(space) = &leaf
            && space.kind() == SyntaxKind::Space
        {
            leaf = before(root, space.offset());
        }
    }
    let end = leaf.as_ref().map_or(0, |l| l.range().end);
    let mut node = leaf;
    while let Some(n) = node {
        if n.parent_kind() == Some(SyntaxKind::Markup) {
            // Paragraphs in columns or across the page are not a line to go on with.
            let columns = n.kind() == SyntaxKind::FuncCall
                && call_name(&n).is_some_and(|name| {
                    name == "columns" || (name == "place" && has_argument(&n, "scope"))
                });
            let columns = columns
                && after(root, pos)
                    .is_none_or(|l| l.kind().is_trivia() || l.kind() == SyntaxKind::RightBracket);
            return n.range().end == end && (columns || is_block_call(&n));
        }
        node = n.parent().cloned();
    }
    false
}

/// Whether `range` holds statements (`#set`, `#show`, `#let`, `#import`).
pub fn is_statement(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::SetRule
            | SyntaxKind::ShowRule
            | SyntaxKind::LetBinding
            | SyntaxKind::ModuleImport
            | SyntaxKind::ModuleInclude
    )
}

/// Whether `pos` is a place where only code can be written.
pub fn in_code(root: &LinkedNode, pos: usize) -> bool {
    if before(root, pos).is_some_and(|l| l.kind() == SyntaxKind::Hash) {
        return true;
    }
    let mut node = root.clone();
    while let Some(child) = node
        .children()
        .find(|c| c.offset() < pos && pos < c.range().end)
    {
        node = child;
    }
    // The spaces between the arguments of a command are code too.
    if matches!(node.kind(), SyntaxKind::Space | SyntaxKind::Parbreak)
        && let Some(parent) = node.parent()
    {
        node = parent.clone();
    }
    let markup = matches!(
        node.kind(),
        SyntaxKind::Markup | SyntaxKind::Strong | SyntaxKind::Emph | SyntaxKind::ContentBlock
    );
    !(markup || is_marked_block(node.kind()) || is_textual(&node))
}

/// The heading or list marker right before `leaf`.
///
/// The space after the marker of an empty item is not part of the item, so looking
/// at siblings would not be enough.
pub fn marker_before<'a>(root: &LinkedNode<'a>, leaf: &LinkedNode) -> Option<LinkedNode<'a>> {
    before(root, leaf.offset()).filter(|l| is_marker(l.kind()))
}

/// The markup directly inside a wrapper or block.
pub fn body<'a>(node: &LinkedNode<'a>) -> Option<LinkedNode<'a>> {
    if node.kind() == SyntaxKind::Markup {
        return Some(node.clone());
    }
    if node.kind() == SyntaxKind::FuncCall {
        let args = node.children().next_back()?;
        let block = args.children().next_back()?;
        return block.children().find(|c| c.kind() == SyntaxKind::Markup);
    }
    node.children().find(|c| c.kind() == SyntaxKind::Markup)
}
