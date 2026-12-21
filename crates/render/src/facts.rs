//! The fact box of D581: a framed table with a caption band. The last row
//! names the reviewer and the day of the review.

use crate::{Html, escape_into};

/// The facts of a page. Templates fill it from the data item of the page
/// (D232).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FactBox {
    /// The caption, most often the title of the page.
    pub caption: String,
    /// The rows, each a label and a value, in order.
    pub rows: Vec<(String, String)>,
    /// Who reviewed the facts, and on which day.
    pub reviewed: Option<(String, String)>,
}

impl FactBox {
    /// Renders the box as a table. Each label and value is escaped.
    #[must_use]
    pub fn to_html(&self) -> Html {
        let mut out = String::from("<table class=\"facts\">\n<caption>");
        escape_into(&self.caption, &mut out);
        out.push_str("</caption>\n");
        for (label, value) in &self.rows {
            out.push_str("<tr><th scope=\"row\">");
            escape_into(label, &mut out);
            out.push_str("</th><td>");
            escape_into(value, &mut out);
            out.push_str("</td></tr>\n");
        }
        if let Some((who, day)) = &self.reviewed {
            out.push_str("<tr><td class=\"reviewed\" colspan=\"2\">Reviewed by ");
            escape_into(who, &mut out);
            out.push_str(" on ");
            escape_into(day, &mut out);
            out.push_str("</td></tr>\n");
        }
        out.push_str("</table>\n");
        Html(out)
    }
}

#[cfg(test)]
mod tests {
    use super::FactBox;

    #[test]
    fn a_fact_box_is_a_table_with_a_caption() {
        let facts = FactBox {
            caption: "Serotonin <transporter>".to_owned(),
            rows: vec![
                ("Gene".to_owned(), "SLC6A4".to_owned()),
                ("Locus".to_owned(), "17q11.2 & more".to_owned()),
            ],
            reviewed: Some(("A. Person".to_owned(), "2026-12-21".to_owned())),
        };
        assert_eq!(
            facts.to_html().as_str(),
            "<table class=\"facts\">\n<caption>Serotonin &lt;transporter&gt;</caption>\n\
             <tr><th scope=\"row\">Gene</th><td>SLC6A4</td></tr>\n\
             <tr><th scope=\"row\">Locus</th><td>17q11.2 &amp; more</td></tr>\n\
             <tr><td class=\"reviewed\" colspan=\"2\">Reviewed by A. Person on 2026-12-21</td></tr>\n\
             </table>\n"
        );
        assert_eq!(
            FactBox::default().to_html().as_str(),
            "<table class=\"facts\">\n<caption></caption>\n</table>\n"
        );
    }
}
