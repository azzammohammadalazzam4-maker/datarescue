//! ENGINE 12 — Recovery Reporting.
//!
//! Produces JSON, a self-contained HTML document (full Arabic RTL support) and
//! a minimal, spec-compliant PDF. The PDF uses the built-in Helvetica font and
//! therefore covers Latin text only; Arabic is fully rendered in HTML, and the
//! PDF states this limitation instead of silently dropping characters.

use crate::json::Json;
use crate::util::{format_utc, now_secs};

#[derive(Clone, Debug)]
pub struct ReportSection {
    pub title: String,
    pub rows: Vec<(String, String)>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Report {
    pub title: String,
    pub generated_utc: String,
    pub case_id: String,
    pub sections: Vec<ReportSection>,
    pub findings: Vec<crate::model::Finding>,
    pub next_steps: Vec<String>,
}

impl Report {
    pub fn new(title: &str, case_id: &str) -> Report {
        Report {
            title: title.to_string(),
            generated_utc: format_utc(now_secs()),
            case_id: case_id.to_string(),
            sections: Vec::new(),
            findings: Vec::new(),
            next_steps: Vec::new(),
        }
    }

    pub fn section(&mut self, title: &str) -> &mut ReportSection {
        self.sections.push(ReportSection {
            title: title.to_string(),
            rows: Vec::new(),
            notes: Vec::new(),
        });
        self.sections.last_mut().expect("just pushed")
    }

    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("product", Json::from(crate::PRODUCT)),
            ("slogan", Json::from(crate::SLOGAN)),
            ("version", Json::from(crate::VERSION)),
            ("title", Json::from(self.title.as_str())),
            ("caseId", Json::from(self.case_id.as_str())),
            ("generatedUtc", Json::from(self.generated_utc.as_str())),
            (
                "sections",
                Json::arr(self.sections.iter().map(|s| {
                    Json::obj(vec![
                        ("title", Json::from(s.title.as_str())),
                        (
                            "rows",
                            Json::arr(s.rows.iter().map(|(k, v)| {
                                Json::obj(vec![
                                    ("label", Json::from(k.as_str())),
                                    ("value", Json::from(v.as_str())),
                                ])
                            })),
                        ),
                        ("notes", Json::str_list(s.notes.clone())),
                    ])
                })),
            ),
            ("findings", Json::arr(self.findings.iter().map(|f| f.to_json()))),
            ("nextSteps", Json::str_list(self.next_steps.clone())),
        ])
    }

    pub fn to_html(&self) -> String {
        let mut out = String::new();
        out.push_str("<!doctype html><html lang=\"ar\" dir=\"auto\"><head><meta charset=\"utf-8\">");
        out.push_str("<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">");
        out.push_str(&format!("<title>{}</title>", escape_html(&self.title)));
        out.push_str(
            "<style>:root{color-scheme:light dark}body{font-family:system-ui,-apple-system,'Segoe UI',Tahoma,sans-serif;margin:0;padding:32px;background:#0b1220;color:#e8eefc;line-height:1.7}h1{font-size:26px;margin:0 0 4px}h2{font-size:17px;margin:28px 0 10px;color:#9fc2ff}.meta{color:#8aa0c4;font-size:13px}table{width:100%;border-collapse:collapse;margin:8px 0 4px;font-size:14px}th,td{text-align:start;padding:8px 10px;border-bottom:1px solid #1e2a44;vertical-align:top}td:first-child{width:32%;color:#9fb3d1}.finding{padding:10px 12px;border-radius:8px;margin:8px 0;border:1px solid #24304d;background:#101a2e}.critical{border-color:#5c2030;background:#1b0f16}.warning{border-color:#5a4a1a;background:#1a1608}.code{font-family:ui-monospace,Consolas,monospace;font-size:12px;color:#8fb0d9}.badge{display:inline-block;font-size:11px;padding:2px 8px;border-radius:999px;background:#1c2942;margin-inline-start:8px}footer{margin-top:36px;color:#6f83a3;font-size:12px}</style>",
        );
        out.push_str("</head><body>");
        out.push_str(&format!("<h1>{}</h1>", escape_html(&self.title)));
        out.push_str(&format!(
            "<div class=\"meta\">{} · {} · {} · case {}</div>",
            crate::PRODUCT,
            crate::VERSION,
            escape_html(&self.generated_utc),
            escape_html(&self.case_id)
        ));
        for section in &self.sections {
            out.push_str(&format!("<h2>{}</h2>", escape_html(&section.title)));
            if !section.rows.is_empty() {
                out.push_str("<table>");
                for (label, value) in &section.rows {
                    out.push_str(&format!(
                        "<tr><td>{}</td><td>{}</td></tr>",
                        escape_html(label),
                        escape_html(value)
                    ));
                }
                out.push_str("</table>");
            }
            for note in &section.notes {
                out.push_str(&format!(
                    "<div class=\"code\">{}</div>",
                    escape_html(note)
                ));
            }
        }
        if !self.findings.is_empty() {
            out.push_str("<h2>Findings</h2>");
            for finding in &self.findings {
                out.push_str(&format!(
                    "<div class=\"finding {}\"><strong>{}</strong><span class=\"badge\">{}</span><div>{}</div><div class=\"code\">{}</div></div>",
                    finding.severity.as_str(),
                    escape_html(&finding.message),
                    finding.severity.as_str(),
                    escape_html(finding.code),
                    escape_html(&finding.evidence)
                ));
            }
        }
        if !self.next_steps.is_empty() {
            out.push_str("<h2>Recommended next steps</h2><ul>");
            for step in &self.next_steps {
                out.push_str(&format!("<li>{}</li>", escape_html(step)));
            }
            out.push_str("</ul>");
        }
        out.push_str(&format!(
            "<footer>{} — {}. Generated locally; no data left this machine.</footer>",
            crate::PRODUCT,
            crate::SLOGAN
        ));
        out.push_str("</body></html>");
        out
    }

    pub fn to_pdf(&self) -> Vec<u8> {
        let mut lines: Vec<String> = Vec::new();
        lines.push(self.title.clone());
        lines.push(format!(
            "{} {} | case {} | {}",
            crate::PRODUCT, crate::VERSION, self.case_id, self.generated_utc
        ));
        lines.push(String::new());
        for section in &self.sections {
            lines.push(section.title.to_uppercase());
            for (label, value) in &section.rows {
                lines.push(format!("{}: {}", label, value));
            }
            for note in &section.notes {
                lines.push(format!("  {}", note));
            }
            lines.push(String::new());
        }
        if !self.findings.is_empty() {
            lines.push("FINDINGS".into());
            for finding in &self.findings {
                lines.push(format!("[{}] {} ({})", finding.severity.as_str(), finding.message, finding.code));
                lines.push(format!("    evidence: {}", finding.evidence));
            }
            lines.push(String::new());
        }
        if !self.next_steps.is_empty() {
            lines.push("NEXT STEPS".into());
            for step in &self.next_steps {
                lines.push(format!("- {}", step));
            }
        }
        lines.push(String::new());
        lines.push(
            "Note: this PDF uses a built-in Latin font. Open the HTML report for full Arabic rendering."
                .into(),
        );
        render_pdf(&lines)
    }
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Minimal PDF 1.4 writer: Helvetica text on A4 pages with wrapping.
fn render_pdf(lines: &[String]) -> Vec<u8> {
    let ascii_lines: Vec<String> = lines
        .iter()
        .map(|line| {
            line.chars()
                .map(|c| if (c as u32) < 128 { c } else { '?' })
                .collect::<String>()
        })
        .collect();

    // Page geometry.
    const PAGE_W: f32 = 595.0;
    const PAGE_H: f32 = 842.0;
    const MARGIN: f32 = 54.0;
    const LINE_H: f32 = 14.0;
    const FONT_SIZE: f32 = 10.0;
    let max_chars = ((PAGE_W - 2.0 * MARGIN) / (FONT_SIZE * 0.5)) as usize;

    let mut wrapped: Vec<String> = Vec::new();
    for line in &ascii_lines {
        if line.is_empty() {
            wrapped.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in line.split(' ') {
            if current.len() + word.len() + 1 > max_chars && !current.is_empty() {
                wrapped.push(current.clone());
                current.clear();
            }
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        }
        wrapped.push(current);
    }

    let lines_per_page = ((PAGE_H - 2.0 * MARGIN) / LINE_H) as usize;
    let page_count = wrapped.len().div_ceil(lines_per_page).max(1);
    let mut objects: Vec<Vec<u8>> = Vec::new();
    let font_obj = 3usize;
    let page_obj_start = 4usize;
    let pages_obj = 2usize;
    let catalog_obj = 1usize;

    // Reserve object slots.
    objects.push(Vec::new()); // 1 catalog
    objects.push(Vec::new()); // 2 pages
    objects.push(Vec::new()); // 3 font
    for _ in 0..page_count {
        objects.push(Vec::new()); // page
        objects.push(Vec::new()); // content
    }

    objects[catalog_obj - 1] = format!("<< /Type /Catalog /Pages {} 0 R >>", pages_obj).into_bytes();
    let kids: Vec<String> = (0..page_count)
        .map(|i| format!("{} 0 R", page_obj_start + i * 2))
        .collect();
    objects[pages_obj - 1] = format!(
        "<< /Type /Pages /Count {} /Kids [{}] >>",
        page_count,
        kids.join(" ")
    )
    .into_bytes();
    objects[font_obj - 1] =
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec();

    for page in 0..page_count {
        let page_id = page_obj_start + page * 2;
        let content_id = page_id + 1;
        let start = page * lines_per_page;
        let end = ((page + 1) * lines_per_page).min(wrapped.len());
        let mut stream = String::from("BT\n");
        stream.push_str(&format!("/F1 {} Tf\n", FONT_SIZE));
        let mut y = PAGE_H - MARGIN;
        for line in &wrapped[start..end] {
            stream.push_str(&format!(
                "1 0 0 1 {:.1} {:.1} Tm\n({}) Tj\n",
                MARGIN,
                y,
                escape_pdf(line)
            ));
            y -= LINE_H;
        }
        stream.push_str("ET\n");
        objects[page_id - 1] = format!(
            "<< /Type /Page /Parent {} 0 R /MediaBox [0 0 {:.0} {:.0}] /Resources << /Font << /F1 {} 0 R >> >> /Contents {} 0 R >>",
            pages_obj, PAGE_W, PAGE_H, font_obj, content_id
        )
        .into_bytes();
        let mut content = format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes();
        content.extend_from_slice(stream.as_bytes());
        content.extend_from_slice(b"\nendstream");
        objects[content_id - 1] = content;
    }

    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n");
    let mut offsets = Vec::new();
    for (index, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref_offset = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        out.extend_from_slice(format!("{:010} 00000 n \n", offset).as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root {} 0 R >>\nstartxref\n{}\n%%EOF\n",
            objects.len() + 1,
            catalog_obj,
            xref_offset
        )
        .as_bytes(),
    );
    out
}

fn escape_pdf(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
}
