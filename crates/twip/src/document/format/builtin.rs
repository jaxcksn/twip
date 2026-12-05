//! Built-in styles: the names a document can use without defining them, with their gallery and list flags.

use std::rc::Rc;

use super::StyleKind;
use super::{
    CharProps, Color, FontRef, ListChoice, ParaBorders, ParaFlag, ParaProps, ScriptClass, ScriptFonts, Style, StyleFormat, StyleMeta, TabStop,
    TableBorders, TableProps, TextBorder, ThemeFace, Toggle, UnderlineProps,
};
use super::{Jc, Leader, LineRule, TabKind, VertAlign};
use crate::document::line::{BorderStyle, Underline};

/// A built-in style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltIn {
    /// Its name.
    pub name: &'static str,
    /// Its id.
    pub id: &'static str,
    /// What it formats.
    pub kind: StyleKind,
    /// Its place in the style lists.
    pub priority: u32,
    /// Hidden from the style lists.
    pub semi_hidden: bool,
    /// Shown in the style lists once it is used.
    pub unhide_when_used: bool,
    /// In the style gallery.
    pub quick: bool,
}

const fn b(name: &'static str, id: &'static str, kind: StyleKind, priority: u32, semi_hidden: bool, unhide_when_used: bool, quick: bool) -> BuiltIn {
    BuiltIn { name, id, kind, priority, semi_hidden, unhide_when_used, quick }
}

use StyleKind::{Character as C, Numbering as N, Paragraph as P, Table as T};

/// Every built-in style, in the order of a new document's latent styles.
pub const BUILT_IN: [BuiltIn; 376] = [
    b("Normal", "Normal", P, 0, false, false, true),
    b("heading 1", "Heading1", P, 9, false, false, true),
    b("heading 2", "Heading2", P, 9, true, true, true),
    b("heading 3", "Heading3", P, 9, true, true, true),
    b("heading 4", "Heading4", P, 9, true, true, true),
    b("heading 5", "Heading5", P, 9, true, true, true),
    b("heading 6", "Heading6", P, 9, true, true, true),
    b("heading 7", "Heading7", P, 9, true, true, true),
    b("heading 8", "Heading8", P, 9, true, true, true),
    b("heading 9", "Heading9", P, 9, true, true, true),
    b("index 1", "Index1", P, 99, true, true, false),
    b("index 2", "Index2", P, 99, true, true, false),
    b("index 3", "Index3", P, 99, true, true, false),
    b("index 4", "Index4", P, 99, true, true, false),
    b("index 5", "Index5", P, 99, true, true, false),
    b("index 6", "Index6", P, 99, true, true, false),
    b("index 7", "Index7", P, 99, true, true, false),
    b("index 8", "Index8", P, 99, true, true, false),
    b("index 9", "Index9", P, 99, true, true, false),
    b("toc 1", "TOC1", P, 39, true, true, false),
    b("toc 2", "TOC2", P, 39, true, true, false),
    b("toc 3", "TOC3", P, 39, true, true, false),
    b("toc 4", "TOC4", P, 39, true, true, false),
    b("toc 5", "TOC5", P, 39, true, true, false),
    b("toc 6", "TOC6", P, 39, true, true, false),
    b("toc 7", "TOC7", P, 39, true, true, false),
    b("toc 8", "TOC8", P, 39, true, true, false),
    b("toc 9", "TOC9", P, 39, true, true, false),
    b("Normal Indent", "NormalIndent", P, 99, true, true, false),
    b("footnote text", "FootnoteText", P, 99, true, true, false),
    b("annotation text", "CommentText", P, 99, true, true, false),
    b("header", "Header", P, 99, true, true, false),
    b("footer", "Footer", P, 99, true, true, false),
    b("index heading", "IndexHeading", P, 99, true, true, false),
    b("caption", "Caption", P, 35, true, true, true),
    b("table of figures", "TableofFigures", P, 99, true, true, false),
    b("envelope address", "EnvelopeAddress", P, 99, true, true, false),
    b("envelope return", "EnvelopeReturn", P, 99, true, true, false),
    b("footnote reference", "FootnoteReference", C, 99, true, true, false),
    b("annotation reference", "CommentReference", C, 99, true, true, false),
    b("line number", "LineNumber", C, 99, true, true, false),
    b("page number", "PageNumber", C, 99, true, true, false),
    b("endnote reference", "EndnoteReference", C, 99, true, true, false),
    b("endnote text", "EndnoteText", P, 99, true, true, false),
    b("table of authorities", "TableofAuthorities", P, 99, true, true, false),
    b("macro", "MacroText", P, 99, true, true, false),
    b("toa heading", "TOAHeading", P, 99, true, true, false),
    b("List", "List", P, 99, true, true, false),
    b("List Bullet", "ListBullet", P, 99, true, true, false),
    b("List Number", "ListNumber", P, 99, true, true, false),
    b("List 2", "List2", P, 99, true, true, false),
    b("List 3", "List3", P, 99, true, true, false),
    b("List 4", "List4", P, 99, true, true, false),
    b("List 5", "List5", P, 99, true, true, false),
    b("List Bullet 2", "ListBullet2", P, 99, true, true, false),
    b("List Bullet 3", "ListBullet3", P, 99, true, true, false),
    b("List Bullet 4", "ListBullet4", P, 99, true, true, false),
    b("List Bullet 5", "ListBullet5", P, 99, true, true, false),
    b("List Number 2", "ListNumber2", P, 99, true, true, false),
    b("List Number 3", "ListNumber3", P, 99, true, true, false),
    b("List Number 4", "ListNumber4", P, 99, true, true, false),
    b("List Number 5", "ListNumber5", P, 99, true, true, false),
    b("Title", "Title", P, 10, false, false, true),
    b("Closing", "Closing", P, 99, true, true, false),
    b("Signature", "Signature", P, 99, true, true, false),
    b("Default Paragraph Font", "DefaultParagraphFont", C, 1, true, true, false),
    b("Body Text", "BodyText", P, 99, true, true, false),
    b("Body Text Indent", "BodyTextIndent", P, 99, true, true, false),
    b("List Continue", "ListContinue", P, 99, true, true, false),
    b("List Continue 2", "ListContinue2", P, 99, true, true, false),
    b("List Continue 3", "ListContinue3", P, 99, true, true, false),
    b("List Continue 4", "ListContinue4", P, 99, true, true, false),
    b("List Continue 5", "ListContinue5", P, 99, true, true, false),
    b("Message Header", "MessageHeader", P, 99, true, true, false),
    b("Subtitle", "Subtitle", P, 11, false, false, true),
    b("Salutation", "Salutation", P, 99, true, true, false),
    b("Date", "Date", P, 99, true, true, false),
    b("Body Text First Indent", "BodyTextFirstIndent", P, 99, true, true, false),
    b("Body Text First Indent 2", "BodyTextFirstIndent2", P, 99, true, true, false),
    b("Note Heading", "NoteHeading", P, 99, true, true, false),
    b("Body Text 2", "BodyText2", P, 99, true, true, false),
    b("Body Text 3", "BodyText3", P, 99, true, true, false),
    b("Body Text Indent 2", "BodyTextIndent2", P, 99, true, true, false),
    b("Body Text Indent 3", "BodyTextIndent3", P, 99, true, true, false),
    b("Block Text", "BlockText", P, 99, true, true, false),
    b("Hyperlink", "Hyperlink", C, 99, true, true, false),
    b("FollowedHyperlink", "FollowedHyperlink", C, 99, true, true, false),
    b("Strong", "Strong", C, 22, false, false, true),
    b("Emphasis", "Emphasis", C, 20, false, false, true),
    b("Document Map", "DocumentMap", P, 99, true, true, false),
    b("Plain Text", "PlainText", P, 99, true, true, false),
    b("E-mail Signature", "E-mailSignature", P, 99, true, true, false),
    b("HTML Top of Form", "HTMLTopofForm", P, 99, true, true, false),
    b("HTML Bottom of Form", "HTMLBottomofForm", P, 99, true, true, false),
    b("Normal (Web)", "NormalWeb", P, 99, true, true, false),
    b("HTML Acronym", "HTMLAcronym", C, 99, true, true, false),
    b("HTML Address", "HTMLAddress", P, 99, true, true, false),
    b("HTML Cite", "HTMLCite", C, 99, true, true, false),
    b("HTML Code", "HTMLCode", C, 99, true, true, false),
    b("HTML Definition", "HTMLDefinition", C, 99, true, true, false),
    b("HTML Keyboard", "HTMLKeyboard", C, 99, true, true, false),
    b("HTML Preformatted", "HTMLPreformatted", P, 99, true, true, false),
    b("HTML Sample", "HTMLSample", C, 99, true, true, false),
    b("HTML Typewriter", "HTMLTypewriter", C, 99, true, true, false),
    b("HTML Variable", "HTMLVariable", C, 99, true, true, false),
    b("Normal Table", "TableNormal", T, 99, true, true, false),
    b("annotation subject", "CommentSubject", P, 99, true, true, false),
    b("No List", "NoList", N, 99, true, true, false),
    b("Outline List 1", "1ai", N, 99, true, true, false),
    b("Outline List 2", "111111", N, 99, true, true, false),
    b("Outline List 3", "ArticleSection", N, 99, true, true, false),
    b("Table Simple 1", "TableSimple1", T, 99, true, true, false),
    b("Table Simple 2", "TableSimple2", T, 99, true, true, false),
    b("Table Simple 3", "TableSimple3", T, 99, true, true, false),
    b("Table Classic 1", "TableClassic1", T, 99, true, true, false),
    b("Table Classic 2", "TableClassic2", T, 99, true, true, false),
    b("Table Classic 3", "TableClassic3", T, 99, true, true, false),
    b("Table Classic 4", "TableClassic4", T, 99, true, true, false),
    b("Table Colorful 1", "TableColorful1", T, 99, true, true, false),
    b("Table Colorful 2", "TableColorful2", T, 99, true, true, false),
    b("Table Colorful 3", "TableColorful3", T, 99, true, true, false),
    b("Table Columns 1", "TableColumns1", T, 99, true, true, false),
    b("Table Columns 2", "TableColumns2", T, 99, true, true, false),
    b("Table Columns 3", "TableColumns3", T, 99, true, true, false),
    b("Table Columns 4", "TableColumns4", T, 99, true, true, false),
    b("Table Columns 5", "TableColumns5", T, 99, true, true, false),
    b("Table Grid 1", "TableGrid1", T, 99, true, true, false),
    b("Table Grid 2", "TableGrid2", T, 99, true, true, false),
    b("Table Grid 3", "TableGrid3", T, 99, true, true, false),
    b("Table Grid 4", "TableGrid4", T, 99, true, true, false),
    b("Table Grid 5", "TableGrid5", T, 99, true, true, false),
    b("Table Grid 6", "TableGrid6", T, 99, true, true, false),
    b("Table Grid 7", "TableGrid7", T, 99, true, true, false),
    b("Table Grid 8", "TableGrid8", T, 99, true, true, false),
    b("Table List 1", "TableList1", T, 99, true, true, false),
    b("Table List 2", "TableList2", T, 99, true, true, false),
    b("Table List 3", "TableList3", T, 99, true, true, false),
    b("Table List 4", "TableList4", T, 99, true, true, false),
    b("Table List 5", "TableList5", T, 99, true, true, false),
    b("Table List 6", "TableList6", T, 99, true, true, false),
    b("Table List 7", "TableList7", T, 99, true, true, false),
    b("Table List 8", "TableList8", T, 99, true, true, false),
    b("Table 3D effects 1", "Table3Deffects1", T, 99, true, true, false),
    b("Table 3D effects 2", "Table3Deffects2", T, 99, true, true, false),
    b("Table 3D effects 3", "Table3Deffects3", T, 99, true, true, false),
    b("Table Contemporary", "TableContemporary", T, 99, true, true, false),
    b("Table Elegant", "TableElegant", T, 99, true, true, false),
    b("Table Professional", "TableProfessional", T, 99, true, true, false),
    b("Table Subtle 1", "TableSubtle1", T, 99, true, true, false),
    b("Table Subtle 2", "TableSubtle2", T, 99, true, true, false),
    b("Table Web 1", "TableWeb1", T, 99, true, true, false),
    b("Table Web 2", "TableWeb2", T, 99, true, true, false),
    b("Table Web 3", "TableWeb3", T, 99, true, true, false),
    b("Balloon Text", "BalloonText", P, 99, true, true, false),
    b("Table Grid", "TableGrid", T, 39, false, false, false),
    b("Table Theme", "TableTheme", T, 99, true, true, false),
    b("Placeholder Text", "PlaceholderText", C, 99, true, false, false),
    b("No Spacing", "NoSpacing", P, 1, false, false, true),
    b("Light Shading", "LightShading", T, 60, false, false, false),
    b("Light List", "LightList", T, 61, false, false, false),
    b("Light Grid", "LightGrid", T, 62, false, false, false),
    b("Medium Shading 1", "MediumShading1", T, 63, false, false, false),
    b("Medium Shading 2", "MediumShading2", T, 64, false, false, false),
    b("Medium List 1", "MediumList1", T, 65, false, false, false),
    b("Medium List 2", "MediumList2", T, 66, false, false, false),
    b("Medium Grid 1", "MediumGrid1", T, 67, false, false, false),
    b("Medium Grid 2", "MediumGrid2", T, 68, false, false, false),
    b("Medium Grid 3", "MediumGrid3", T, 69, false, false, false),
    b("Dark List", "DarkList", T, 70, false, false, false),
    b("Colorful Shading", "ColorfulShading", T, 71, false, false, false),
    b("Colorful List", "ColorfulList", T, 72, false, false, false),
    b("Colorful Grid", "ColorfulGrid", T, 73, false, false, false),
    b("Light Shading Accent 1", "LightShading-Accent1", T, 60, false, false, false),
    b("Light List Accent 1", "LightList-Accent1", T, 61, false, false, false),
    b("Light Grid Accent 1", "LightGrid-Accent1", T, 62, false, false, false),
    b("Medium Shading 1 Accent 1", "MediumShading1-Accent1", T, 63, false, false, false),
    b("Medium Shading 2 Accent 1", "MediumShading2-Accent1", T, 64, false, false, false),
    b("Medium List 1 Accent 1", "MediumList1-Accent1", T, 65, false, false, false),
    b("Revision", "Revision", P, 99, true, false, false),
    b("List Paragraph", "ListParagraph", P, 34, false, false, true),
    b("Quote", "Quote", P, 29, false, false, true),
    b("Intense Quote", "IntenseQuote", P, 30, false, false, true),
    b("Medium List 2 Accent 1", "MediumList2-Accent1", T, 66, false, false, false),
    b("Medium Grid 1 Accent 1", "MediumGrid1-Accent1", T, 67, false, false, false),
    b("Medium Grid 2 Accent 1", "MediumGrid2-Accent1", T, 68, false, false, false),
    b("Medium Grid 3 Accent 1", "MediumGrid3-Accent1", T, 69, false, false, false),
    b("Dark List Accent 1", "DarkList-Accent1", T, 70, false, false, false),
    b("Colorful Shading Accent 1", "ColorfulShading-Accent1", T, 71, false, false, false),
    b("Colorful List Accent 1", "ColorfulList-Accent1", T, 72, false, false, false),
    b("Colorful Grid Accent 1", "ColorfulGrid-Accent1", T, 73, false, false, false),
    b("Light Shading Accent 2", "LightShading-Accent2", T, 60, false, false, false),
    b("Light List Accent 2", "LightList-Accent2", T, 61, false, false, false),
    b("Light Grid Accent 2", "LightGrid-Accent2", T, 62, false, false, false),
    b("Medium Shading 1 Accent 2", "MediumShading1-Accent2", T, 63, false, false, false),
    b("Medium Shading 2 Accent 2", "MediumShading2-Accent2", T, 64, false, false, false),
    b("Medium List 1 Accent 2", "MediumList1-Accent2", T, 65, false, false, false),
    b("Medium List 2 Accent 2", "MediumList2-Accent2", T, 66, false, false, false),
    b("Medium Grid 1 Accent 2", "MediumGrid1-Accent2", T, 67, false, false, false),
    b("Medium Grid 2 Accent 2", "MediumGrid2-Accent2", T, 68, false, false, false),
    b("Medium Grid 3 Accent 2", "MediumGrid3-Accent2", T, 69, false, false, false),
    b("Dark List Accent 2", "DarkList-Accent2", T, 70, false, false, false),
    b("Colorful Shading Accent 2", "ColorfulShading-Accent2", T, 71, false, false, false),
    b("Colorful List Accent 2", "ColorfulList-Accent2", T, 72, false, false, false),
    b("Colorful Grid Accent 2", "ColorfulGrid-Accent2", T, 73, false, false, false),
    b("Light Shading Accent 3", "LightShading-Accent3", T, 60, false, false, false),
    b("Light List Accent 3", "LightList-Accent3", T, 61, false, false, false),
    b("Light Grid Accent 3", "LightGrid-Accent3", T, 62, false, false, false),
    b("Medium Shading 1 Accent 3", "MediumShading1-Accent3", T, 63, false, false, false),
    b("Medium Shading 2 Accent 3", "MediumShading2-Accent3", T, 64, false, false, false),
    b("Medium List 1 Accent 3", "MediumList1-Accent3", T, 65, false, false, false),
    b("Medium List 2 Accent 3", "MediumList2-Accent3", T, 66, false, false, false),
    b("Medium Grid 1 Accent 3", "MediumGrid1-Accent3", T, 67, false, false, false),
    b("Medium Grid 2 Accent 3", "MediumGrid2-Accent3", T, 68, false, false, false),
    b("Medium Grid 3 Accent 3", "MediumGrid3-Accent3", T, 69, false, false, false),
    b("Dark List Accent 3", "DarkList-Accent3", T, 70, false, false, false),
    b("Colorful Shading Accent 3", "ColorfulShading-Accent3", T, 71, false, false, false),
    b("Colorful List Accent 3", "ColorfulList-Accent3", T, 72, false, false, false),
    b("Colorful Grid Accent 3", "ColorfulGrid-Accent3", T, 73, false, false, false),
    b("Light Shading Accent 4", "LightShading-Accent4", T, 60, false, false, false),
    b("Light List Accent 4", "LightList-Accent4", T, 61, false, false, false),
    b("Light Grid Accent 4", "LightGrid-Accent4", T, 62, false, false, false),
    b("Medium Shading 1 Accent 4", "MediumShading1-Accent4", T, 63, false, false, false),
    b("Medium Shading 2 Accent 4", "MediumShading2-Accent4", T, 64, false, false, false),
    b("Medium List 1 Accent 4", "MediumList1-Accent4", T, 65, false, false, false),
    b("Medium List 2 Accent 4", "MediumList2-Accent4", T, 66, false, false, false),
    b("Medium Grid 1 Accent 4", "MediumGrid1-Accent4", T, 67, false, false, false),
    b("Medium Grid 2 Accent 4", "MediumGrid2-Accent4", T, 68, false, false, false),
    b("Medium Grid 3 Accent 4", "MediumGrid3-Accent4", T, 69, false, false, false),
    b("Dark List Accent 4", "DarkList-Accent4", T, 70, false, false, false),
    b("Colorful Shading Accent 4", "ColorfulShading-Accent4", T, 71, false, false, false),
    b("Colorful List Accent 4", "ColorfulList-Accent4", T, 72, false, false, false),
    b("Colorful Grid Accent 4", "ColorfulGrid-Accent4", T, 73, false, false, false),
    b("Light Shading Accent 5", "LightShading-Accent5", T, 60, false, false, false),
    b("Light List Accent 5", "LightList-Accent5", T, 61, false, false, false),
    b("Light Grid Accent 5", "LightGrid-Accent5", T, 62, false, false, false),
    b("Medium Shading 1 Accent 5", "MediumShading1-Accent5", T, 63, false, false, false),
    b("Medium Shading 2 Accent 5", "MediumShading2-Accent5", T, 64, false, false, false),
    b("Medium List 1 Accent 5", "MediumList1-Accent5", T, 65, false, false, false),
    b("Medium List 2 Accent 5", "MediumList2-Accent5", T, 66, false, false, false),
    b("Medium Grid 1 Accent 5", "MediumGrid1-Accent5", T, 67, false, false, false),
    b("Medium Grid 2 Accent 5", "MediumGrid2-Accent5", T, 68, false, false, false),
    b("Medium Grid 3 Accent 5", "MediumGrid3-Accent5", T, 69, false, false, false),
    b("Dark List Accent 5", "DarkList-Accent5", T, 70, false, false, false),
    b("Colorful Shading Accent 5", "ColorfulShading-Accent5", T, 71, false, false, false),
    b("Colorful List Accent 5", "ColorfulList-Accent5", T, 72, false, false, false),
    b("Colorful Grid Accent 5", "ColorfulGrid-Accent5", T, 73, false, false, false),
    b("Light Shading Accent 6", "LightShading-Accent6", T, 60, false, false, false),
    b("Light List Accent 6", "LightList-Accent6", T, 61, false, false, false),
    b("Light Grid Accent 6", "LightGrid-Accent6", T, 62, false, false, false),
    b("Medium Shading 1 Accent 6", "MediumShading1-Accent6", T, 63, false, false, false),
    b("Medium Shading 2 Accent 6", "MediumShading2-Accent6", T, 64, false, false, false),
    b("Medium List 1 Accent 6", "MediumList1-Accent6", T, 65, false, false, false),
    b("Medium List 2 Accent 6", "MediumList2-Accent6", T, 66, false, false, false),
    b("Medium Grid 1 Accent 6", "MediumGrid1-Accent6", T, 67, false, false, false),
    b("Medium Grid 2 Accent 6", "MediumGrid2-Accent6", T, 68, false, false, false),
    b("Medium Grid 3 Accent 6", "MediumGrid3-Accent6", T, 69, false, false, false),
    b("Dark List Accent 6", "DarkList-Accent6", T, 70, false, false, false),
    b("Colorful Shading Accent 6", "ColorfulShading-Accent6", T, 71, false, false, false),
    b("Colorful List Accent 6", "ColorfulList-Accent6", T, 72, false, false, false),
    b("Colorful Grid Accent 6", "ColorfulGrid-Accent6", T, 73, false, false, false),
    b("Subtle Emphasis", "SubtleEmphasis", C, 19, false, false, true),
    b("Intense Emphasis", "IntenseEmphasis", C, 21, false, false, true),
    b("Subtle Reference", "SubtleReference", C, 31, false, false, true),
    b("Intense Reference", "IntenseReference", C, 32, false, false, true),
    b("Book Title", "BookTitle", C, 33, false, false, true),
    b("Bibliography", "Bibliography", P, 37, true, true, false),
    b("TOC Heading", "TOCHeading", P, 39, true, true, true),
    b("Plain Table 1", "PlainTable1", T, 41, false, false, false),
    b("Plain Table 2", "PlainTable2", T, 42, false, false, false),
    b("Plain Table 3", "PlainTable3", T, 43, false, false, false),
    b("Plain Table 4", "PlainTable4", T, 44, false, false, false),
    b("Plain Table 5", "PlainTable5", T, 45, false, false, false),
    b("Grid Table Light", "TableGridLight", T, 40, false, false, false),
    b("Grid Table 1 Light", "GridTable1Light", T, 46, false, false, false),
    b("Grid Table 2", "GridTable2", T, 47, false, false, false),
    b("Grid Table 3", "GridTable3", T, 48, false, false, false),
    b("Grid Table 4", "GridTable4", T, 49, false, false, false),
    b("Grid Table 5 Dark", "GridTable5Dark", T, 50, false, false, false),
    b("Grid Table 6 Colorful", "GridTable6Colorful", T, 51, false, false, false),
    b("Grid Table 7 Colorful", "GridTable7Colorful", T, 52, false, false, false),
    b("Grid Table 1 Light Accent 1", "GridTable1Light-Accent1", T, 46, false, false, false),
    b("Grid Table 2 Accent 1", "GridTable2-Accent1", T, 47, false, false, false),
    b("Grid Table 3 Accent 1", "GridTable3-Accent1", T, 48, false, false, false),
    b("Grid Table 4 Accent 1", "GridTable4-Accent1", T, 49, false, false, false),
    b("Grid Table 5 Dark Accent 1", "GridTable5Dark-Accent1", T, 50, false, false, false),
    b("Grid Table 6 Colorful Accent 1", "GridTable6Colorful-Accent1", T, 51, false, false, false),
    b("Grid Table 7 Colorful Accent 1", "GridTable7Colorful-Accent1", T, 52, false, false, false),
    b("Grid Table 1 Light Accent 2", "GridTable1Light-Accent2", T, 46, false, false, false),
    b("Grid Table 2 Accent 2", "GridTable2-Accent2", T, 47, false, false, false),
    b("Grid Table 3 Accent 2", "GridTable3-Accent2", T, 48, false, false, false),
    b("Grid Table 4 Accent 2", "GridTable4-Accent2", T, 49, false, false, false),
    b("Grid Table 5 Dark Accent 2", "GridTable5Dark-Accent2", T, 50, false, false, false),
    b("Grid Table 6 Colorful Accent 2", "GridTable6Colorful-Accent2", T, 51, false, false, false),
    b("Grid Table 7 Colorful Accent 2", "GridTable7Colorful-Accent2", T, 52, false, false, false),
    b("Grid Table 1 Light Accent 3", "GridTable1Light-Accent3", T, 46, false, false, false),
    b("Grid Table 2 Accent 3", "GridTable2-Accent3", T, 47, false, false, false),
    b("Grid Table 3 Accent 3", "GridTable3-Accent3", T, 48, false, false, false),
    b("Grid Table 4 Accent 3", "GridTable4-Accent3", T, 49, false, false, false),
    b("Grid Table 5 Dark Accent 3", "GridTable5Dark-Accent3", T, 50, false, false, false),
    b("Grid Table 6 Colorful Accent 3", "GridTable6Colorful-Accent3", T, 51, false, false, false),
    b("Grid Table 7 Colorful Accent 3", "GridTable7Colorful-Accent3", T, 52, false, false, false),
    b("Grid Table 1 Light Accent 4", "GridTable1Light-Accent4", T, 46, false, false, false),
    b("Grid Table 2 Accent 4", "GridTable2-Accent4", T, 47, false, false, false),
    b("Grid Table 3 Accent 4", "GridTable3-Accent4", T, 48, false, false, false),
    b("Grid Table 4 Accent 4", "GridTable4-Accent4", T, 49, false, false, false),
    b("Grid Table 5 Dark Accent 4", "GridTable5Dark-Accent4", T, 50, false, false, false),
    b("Grid Table 6 Colorful Accent 4", "GridTable6Colorful-Accent4", T, 51, false, false, false),
    b("Grid Table 7 Colorful Accent 4", "GridTable7Colorful-Accent4", T, 52, false, false, false),
    b("Grid Table 1 Light Accent 5", "GridTable1Light-Accent5", T, 46, false, false, false),
    b("Grid Table 2 Accent 5", "GridTable2-Accent5", T, 47, false, false, false),
    b("Grid Table 3 Accent 5", "GridTable3-Accent5", T, 48, false, false, false),
    b("Grid Table 4 Accent 5", "GridTable4-Accent5", T, 49, false, false, false),
    b("Grid Table 5 Dark Accent 5", "GridTable5Dark-Accent5", T, 50, false, false, false),
    b("Grid Table 6 Colorful Accent 5", "GridTable6Colorful-Accent5", T, 51, false, false, false),
    b("Grid Table 7 Colorful Accent 5", "GridTable7Colorful-Accent5", T, 52, false, false, false),
    b("Grid Table 1 Light Accent 6", "GridTable1Light-Accent6", T, 46, false, false, false),
    b("Grid Table 2 Accent 6", "GridTable2-Accent6", T, 47, false, false, false),
    b("Grid Table 3 Accent 6", "GridTable3-Accent6", T, 48, false, false, false),
    b("Grid Table 4 Accent 6", "GridTable4-Accent6", T, 49, false, false, false),
    b("Grid Table 5 Dark Accent 6", "GridTable5Dark-Accent6", T, 50, false, false, false),
    b("Grid Table 6 Colorful Accent 6", "GridTable6Colorful-Accent6", T, 51, false, false, false),
    b("Grid Table 7 Colorful Accent 6", "GridTable7Colorful-Accent6", T, 52, false, false, false),
    b("List Table 1 Light", "ListTable1Light", T, 46, false, false, false),
    b("List Table 2", "ListTable2", T, 47, false, false, false),
    b("List Table 3", "ListTable3", T, 48, false, false, false),
    b("List Table 4", "ListTable4", T, 49, false, false, false),
    b("List Table 5 Dark", "ListTable5Dark", T, 50, false, false, false),
    b("List Table 6 Colorful", "ListTable6Colorful", T, 51, false, false, false),
    b("List Table 7 Colorful", "ListTable7Colorful", T, 52, false, false, false),
    b("List Table 1 Light Accent 1", "ListTable1Light-Accent1", T, 46, false, false, false),
    b("List Table 2 Accent 1", "ListTable2-Accent1", T, 47, false, false, false),
    b("List Table 3 Accent 1", "ListTable3-Accent1", T, 48, false, false, false),
    b("List Table 4 Accent 1", "ListTable4-Accent1", T, 49, false, false, false),
    b("List Table 5 Dark Accent 1", "ListTable5Dark-Accent1", T, 50, false, false, false),
    b("List Table 6 Colorful Accent 1", "ListTable6Colorful-Accent1", T, 51, false, false, false),
    b("List Table 7 Colorful Accent 1", "ListTable7Colorful-Accent1", T, 52, false, false, false),
    b("List Table 1 Light Accent 2", "ListTable1Light-Accent2", T, 46, false, false, false),
    b("List Table 2 Accent 2", "ListTable2-Accent2", T, 47, false, false, false),
    b("List Table 3 Accent 2", "ListTable3-Accent2", T, 48, false, false, false),
    b("List Table 4 Accent 2", "ListTable4-Accent2", T, 49, false, false, false),
    b("List Table 5 Dark Accent 2", "ListTable5Dark-Accent2", T, 50, false, false, false),
    b("List Table 6 Colorful Accent 2", "ListTable6Colorful-Accent2", T, 51, false, false, false),
    b("List Table 7 Colorful Accent 2", "ListTable7Colorful-Accent2", T, 52, false, false, false),
    b("List Table 1 Light Accent 3", "ListTable1Light-Accent3", T, 46, false, false, false),
    b("List Table 2 Accent 3", "ListTable2-Accent3", T, 47, false, false, false),
    b("List Table 3 Accent 3", "ListTable3-Accent3", T, 48, false, false, false),
    b("List Table 4 Accent 3", "ListTable4-Accent3", T, 49, false, false, false),
    b("List Table 5 Dark Accent 3", "ListTable5Dark-Accent3", T, 50, false, false, false),
    b("List Table 6 Colorful Accent 3", "ListTable6Colorful-Accent3", T, 51, false, false, false),
    b("List Table 7 Colorful Accent 3", "ListTable7Colorful-Accent3", T, 52, false, false, false),
    b("List Table 1 Light Accent 4", "ListTable1Light-Accent4", T, 46, false, false, false),
    b("List Table 2 Accent 4", "ListTable2-Accent4", T, 47, false, false, false),
    b("List Table 3 Accent 4", "ListTable3-Accent4", T, 48, false, false, false),
    b("List Table 4 Accent 4", "ListTable4-Accent4", T, 49, false, false, false),
    b("List Table 5 Dark Accent 4", "ListTable5Dark-Accent4", T, 50, false, false, false),
    b("List Table 6 Colorful Accent 4", "ListTable6Colorful-Accent4", T, 51, false, false, false),
    b("List Table 7 Colorful Accent 4", "ListTable7Colorful-Accent4", T, 52, false, false, false),
    b("List Table 1 Light Accent 5", "ListTable1Light-Accent5", T, 46, false, false, false),
    b("List Table 2 Accent 5", "ListTable2-Accent5", T, 47, false, false, false),
    b("List Table 3 Accent 5", "ListTable3-Accent5", T, 48, false, false, false),
    b("List Table 4 Accent 5", "ListTable4-Accent5", T, 49, false, false, false),
    b("List Table 5 Dark Accent 5", "ListTable5Dark-Accent5", T, 50, false, false, false),
    b("List Table 6 Colorful Accent 5", "ListTable6Colorful-Accent5", T, 51, false, false, false),
    b("List Table 7 Colorful Accent 5", "ListTable7Colorful-Accent5", T, 52, false, false, false),
    b("List Table 1 Light Accent 6", "ListTable1Light-Accent6", T, 46, false, false, false),
    b("List Table 2 Accent 6", "ListTable2-Accent6", T, 47, false, false, false),
    b("List Table 3 Accent 6", "ListTable3-Accent6", T, 48, false, false, false),
    b("List Table 4 Accent 6", "ListTable4-Accent6", T, 49, false, false, false),
    b("List Table 5 Dark Accent 6", "ListTable5Dark-Accent6", T, 50, false, false, false),
    b("List Table 6 Colorful Accent 6", "ListTable6Colorful-Accent6", T, 51, false, false, false),
    b("List Table 7 Colorful Accent 6", "ListTable7Colorful-Accent6", T, 52, false, false, false),
    b("Mention", "Mention", C, 99, true, true, false),
    b("Smart Hyperlink", "SmartHyperlink", C, 99, true, true, false),
    b("Hashtag", "Hashtag", C, 99, true, true, false),
    b("Unresolved Mention", "UnresolvedMention", C, 99, true, true, false),
    b("Smart Link", "SmartLink", C, 99, true, true, false),
];

/// Heading fonts: the theme's major ones.
fn major() -> ScriptFonts<Option<FontRef>> {
    let theme = |script| Some(FontRef::Theme { face: ThemeFace::Major, script });
    ScriptFonts {
        latin: theme(ScriptClass::LatinExtended),
        latin_extended: theme(ScriptClass::LatinExtended),
        east_asian: theme(ScriptClass::EastAsian),
        complex: theme(ScriptClass::Complex),
    }
}

/// Space before and after, points.
fn spaced(before: Option<f64>, after: Option<f64>) -> ParaProps {
    ParaProps { space_before: before, space_after: after, ..ParaProps::default() }
}

/// Single line spacing with `after` points after.
fn single(after: f64) -> ParaProps {
    ParaProps { space_after: Some(after), line: Some(240.0), line_rule: Some(LineRule::Auto), ..ParaProps::default() }
}

/// `p` with the on/off properties `flags` on.
fn with_flags(mut p: ParaProps, flags: &[ParaFlag]) -> ParaProps {
    for f in flags {
        p.flags.put(*f, true);
    }
    p
}

/// Text in `color`, `size` points when given, with the on/off properties `toggles` on.
fn text(toggles: &[Toggle], color: Option<u32>, size: Option<f64>) -> CharProps {
    let mut c = CharProps { color: color.map(Color::Rgb), size, complex_size: size, ..CharProps::default() };
    for t in toggles {
        c.toggles.put(*t, true);
    }
    c
}

const ITALIC: &[Toggle] = &[Toggle::ITALIC, Toggle::ITALIC_COMPLEX];
const BOLD: &[Toggle] = &[Toggle::BOLD, Toggle::BOLD_COMPLEX];

/// A single line `width` points wide, `space` points from the text.
fn line(width: f64, space: f64, color: Color) -> TextBorder {
    TextBorder { style: BorderStyle::Single, width, space, shadow: false, color: Some(color) }
}

/// The paragraph and run properties Word gives a built-in style it adds to a document (its current defaults, the
/// Office theme's colours as values); none for the rest.
fn formatting(id: &str) -> (ParaProps, CharProps) {
    let heading = |n: i64, before: f64, after: f64, run: CharProps| {
        let p = ParaProps { outline_level: Some(n - 1), ..spaced(Some(before), Some(after)) };
        (with_flags(p, &[ParaFlag::KEEP_NEXT, ParaFlag::KEEP_LINES]), run)
    };
    let major_text = |color: u32, size: f64| CharProps { fonts: major(), ..text(&[], Some(color), Some(size)) };
    let toc = |n: u32| (ParaProps { indent_left: Some(f64::from(12 * (n - 1))), ..spaced(None, Some(5.0)) }, CharProps::default());
    let run = |c: CharProps| (ParaProps::default(), c);
    let none = || (ParaProps::default(), CharProps::default());
    let blue = 0x0F4761;
    match id {
        "Heading1" => heading(1, 18.0, 4.0, major_text(blue, 20.0)),
        "Heading2" => heading(2, 8.0, 4.0, major_text(blue, 16.0)),
        "Heading3" => heading(3, 8.0, 4.0, text(&[], Some(blue), Some(14.0))),
        "Heading4" => heading(4, 4.0, 2.0, text(ITALIC, Some(blue), None)),
        "Heading5" => heading(5, 4.0, 2.0, text(&[], Some(blue), None)),
        "Heading6" => heading(6, 2.0, 0.0, text(ITALIC, Some(0x595959), None)),
        "Heading7" => heading(7, 2.0, 0.0, text(&[], Some(0x595959), None)),
        "Heading8" => heading(8, 0.0, 0.0, text(ITALIC, Some(0x272727), None)),
        "Heading9" => heading(9, 0.0, 0.0, text(&[], Some(0x272727), None)),
        "Title" => (
            with_flags(single(4.0), &[ParaFlag::CONTEXTUAL]),
            CharProps { fonts: major(), spacing: Some(-0.5), kern: Some(14.0), ..text(&[], None, Some(28.0)) },
        ),
        "Subtitle" => (spaced(None, Some(8.0)), CharProps { spacing: Some(0.75), ..text(&[], Some(0x595959), Some(14.0)) }),
        "Quote" => (ParaProps { align: Some(Jc::Center), ..spaced(Some(8.0), None) }, text(ITALIC, Some(0x404040), None)),
        "IntenseQuote" => {
            let edge = Some(line(0.5, 10.0, Color::Rgb(blue)));
            let borders = ParaBorders { top: edge, bottom: edge, ..ParaBorders::default() };
            let p =
                ParaProps { borders, indent_left: Some(43.2), indent_right: Some(43.2), align: Some(Jc::Center), ..spaced(Some(18.0), Some(18.0)) };
            (p, text(ITALIC, Some(blue), None))
        }
        "ListParagraph" => (with_flags(ParaProps { indent_left: Some(36.0), ..ParaProps::default() }, &[ParaFlag::CONTEXTUAL]), CharProps::default()),
        "NoSpacing" => (single(0.0), CharProps::default()),
        "Caption" => (single(10.0), text(ITALIC, Some(0x0E2841), Some(9.0))),
        // Out of a list Heading 1 numbers in.
        "TOCHeading" => (ParaProps { list: Some(ListChoice::None), outline_level: Some(9), ..ParaProps::default() }, CharProps::default()),
        "TableofFigures" => (spaced(None, Some(0.0)), CharProps::default()),
        "Header" | "Footer" => {
            let tab = |pos, kind| TabStop { pos, kind, leader: Leader::None };
            (ParaProps { tabs: vec![tab(234.0, TabKind::Center), tab(468.0, TabKind::Right)], ..single(0.0) }, CharProps::default())
        }
        "FootnoteText" | "EndnoteText" | "CommentText" => (single(0.0), text(&[], None, Some(10.0))),
        "FootnoteReference" | "EndnoteReference" => run(CharProps { vertical: Some(VertAlign::Superscript), ..CharProps::default() }),
        "CommentReference" => run(text(&[], None, Some(8.0))),
        "Hyperlink" => {
            run(CharProps { underline: Some(UnderlineProps { style: Underline::Single, color: None }), ..text(&[], Some(0x467886), None) })
        }
        "FollowedHyperlink" => {
            run(CharProps { underline: Some(UnderlineProps { style: Underline::Single, color: None }), ..text(&[], Some(0x96607D), None) })
        }
        "Strong" => run(text(BOLD, None, None)),
        "Emphasis" => run(text(ITALIC, None, None)),
        "SubtleEmphasis" => run(text(ITALIC, Some(0x404040), None)),
        "IntenseEmphasis" => run(text(ITALIC, Some(blue), None)),
        "SubtleReference" => run(text(&[Toggle::SMALL_CAPS], Some(0x5A5A5A), None)),
        "IntenseReference" => {
            run(CharProps { spacing: Some(0.25), ..text(&[Toggle::BOLD, Toggle::BOLD_COMPLEX, Toggle::SMALL_CAPS], Some(blue), None) })
        }
        "BookTitle" => {
            run(CharProps { spacing: Some(0.25), ..text(&[Toggle::BOLD, Toggle::BOLD_COMPLEX, Toggle::ITALIC, Toggle::ITALIC_COMPLEX], None, None) })
        }
        id if id.len() == 4 && id.starts_with("TOC") => id[3..].parse().map_or_else(|_| none(), toc),
        _ => none(),
    }
}

/// `b` as Word adds it to a document that lacks it: its name, kind, list flags, base (the default style of its kind)
/// and formatting.
pub fn definition(b: &BuiltIn) -> Style {
    let base = match (b.kind, b.id) {
        (_, "Normal" | "DefaultParagraphFont" | "TableNormal" | "NoList") => None,
        // Word's TOC Heading is Heading 1 at body text level.
        (_, "TOCHeading") => Some("Heading1"),
        (StyleKind::Paragraph, _) => Some("Normal"),
        (StyleKind::Character, _) => Some("DefaultParagraphFont"),
        (StyleKind::Table, _) => Some("TableNormal"),
        (StyleKind::Numbering, _) => None,
    };
    let next = b.kind == StyleKind::Paragraph && (b.id.starts_with("Heading") || matches!(b.id, "TOCHeading" | "TableofFigures"));
    let on = |v: bool| v.then_some(true);
    let (mut para, char) = formatting(b.id);
    if b.kind != StyleKind::Paragraph {
        para = ParaProps::default();
    }
    let mut table = TableProps::default();
    if b.id == "TableGrid" {
        let edge = Some(line(0.5, 0.0, Color::Auto));
        table.borders = TableBorders { top: edge, left: edge, bottom: edge, right: edge, inside_h: edge, inside_v: edge, ..TableBorders::default() };
        para = single(0.0);
    }
    Style {
        id: b.id.into(),
        kind: b.kind,
        name: Some(b.name.into()),
        based_on: base.map(Rc::from),
        next: next.then(|| Rc::from("Normal")),
        priority: Some(b.priority),
        quick: on(b.quick),
        meta: StyleMeta { semi_hidden: on(b.semi_hidden), unhide_when_used: on(b.unhide_when_used), ..StyleMeta::default() },
        format: StyleFormat { para, char, table, ..StyleFormat::default() },
        ..Style::default()
    }
}

/// The built-in style with this name (compared without case) or id.
pub fn built_in(name_or_id: &str) -> Option<&'static BuiltIn> {
    BUILT_IN.iter().find(|b| b.name.eq_ignore_ascii_case(name_or_id) || b.id == name_or_id)
}
