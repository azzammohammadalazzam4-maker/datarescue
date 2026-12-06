//! ENGINE 09 — Recovery Intelligence.
//!
//! Selects recovery methods from explicit rules over real evidence. Feasibility
//! is expressed as a class plus reasoning, never as an invented percentage.

use crate::corruption::CorruptionReport;
use crate::inspect::Inspection;
use crate::json::Json;
use crate::signatures::Format;

#[derive(Clone, Debug)]
pub struct Recommendation {
    pub method: String,
    pub applicable: bool,
    pub rationale: String,
    pub evidence: Vec<String>,
    pub risk: String,
    pub order: u8,
}

impl Recommendation {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("method", Json::from(self.method.as_str())),
            ("applicable", Json::Bool(self.applicable)),
            ("rationale", Json::from(self.rationale.as_str())),
            ("risk", Json::from(self.risk.as_str())),
            ("order", Json::Uint(self.order as u64)),
            ("evidence", Json::str_list(self.evidence.clone())),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub format: String,
    pub damage_class: String,
    pub feasibility: String,
    pub recommendations: Vec<Recommendation>,
    pub notes: Vec<String>,
}

impl Plan {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("format", Json::from(self.format.as_str())),
            ("damageClass", Json::from(self.damage_class.as_str())),
            ("feasibility", Json::from(self.feasibility.as_str())),
            (
                "recommendations",
                Json::arr(self.recommendations.iter().map(|r| r.to_json())),
            ),
            ("notes", Json::str_list(self.notes.clone())),
        ])
    }
}

fn damage_class(validation_valid: bool, partial: bool, findings: &[crate::model::Finding]) -> &'static str {
    if validation_valid {
        return "intact";
    }
    if findings.iter().any(|f| f.code == "CORRUPT_ZERO_REGION") {
        return "partially-overwritten";
    }
    if findings.iter().any(|f| f.code.starts_with("CORRUPT_SHORT")) {
        return "truncated";
    }
    if partial {
        return "structurally-damaged";
    }
    "severely-damaged"
}

/// Evaluates the evidence for one file and returns an ordered plan.
pub fn plan(inspection: &Inspection, corruption: Option<&CorruptionReport>) -> Plan {
    let validation = &inspection.validation;
    let findings: Vec<crate::model::Finding> = corruption
        .map(|c| c.findings.clone())
        .unwrap_or_else(|| validation.findings.clone());
    let class = damage_class(validation.valid, validation.partial, &findings);
    let mut recs = Vec::new();
    let mut notes = Vec::new();

    let extent_evidence = format!(
        "structural extent: {} of {} bytes usable",
        validation.usable_length.unwrap_or(0),
        inspection.size
    );

    // 1. Verification-only path.
    recs.push(Recommendation {
        method: "verify-only".into(),
        applicable: validation.valid,
        rationale: if validation.valid {
            "the file already satisfies every structural rule for its format; no repair is needed".into()
        } else {
            "structural validation failed, so verification alone would not recover content".into()
        },
        evidence: vec![
            extent_evidence.clone(),
            format!("{} structural finding(s)", validation.findings.len()),
        ],
        risk: "none (read-only)".into(),
        order: 10,
    });

    // 2. Structural reconstruction.
    let recon_applicable = match inspection.detected {
        Format::Pdf => validation
            .details
            .iter()
            .any(|(k, v)| k == "objects" && v.parse::<u64>().unwrap_or(0) > 0),
        Format::Png => validation.details.iter().any(|(k, _)| k == "width"),
        Format::Zip | Format::Docx => true,
        Format::Mp4 => validation.details.iter().any(|(k, _)| k == "moovPresent")
            || validation.valid,
        Format::Sqlite => true,
        Format::Mp3 => validation
            .details
            .iter()
            .any(|(k, v)| k == "completeFrames" && v.parse::<u64>().unwrap_or(0) > 0),
        Format::Jpeg => true,
        _ => false,
    };
    recs.push(Recommendation {
        method: "structural-reconstruction".into(),
        applicable: recon_applicable && !validation.valid,
        rationale: if recon_applicable {
            "enough internal structure survives to rebuild the container that makes the payload readable".into()
        } else {
            "no container structures survived that could be rebuilt from this data".into()
        },
        evidence: validation
            .details
            .iter()
            .map(|(k, v)| format!("{k} = {v}"))
            .collect(),
        risk: "low: writes only to a separate destination; the source is opened read-only".into(),
        order: 20,
    });

    // 3. Signature carving from unallocated space.
    recs.push(Recommendation {
        method: "signature-carving".into(),
        applicable: !validation.valid || inspection.detected == Format::Unknown,
        rationale: "when headers survive in unallocated space, content can be carved without any filesystem metadata".into(),
        evidence: vec![format!(
            "detected format: {}",
            inspection.detected.name()
        )],
        risk: "medium: carved files may be fragments; every candidate must be verified".into(),
        order: 30,
    });

    // 4. Database row-level salvage.
    if inspection.detected == Format::Sqlite {
        recs.push(Recommendation {
            method: "database-row-salvage".into(),
            applicable: true,
            rationale: "SQLite stores rows independently per page, so records survive local page damage".into(),
            evidence: vec!["page-level parsing available for this format".into()],
            risk: "low: reads pages, writes exports elsewhere".into(),
            order: 25,
        });
    }

    // 5. Filesystem-level deletion recovery, keyed on the volume state.
    notes.push(
        "Filesystem-level recovery (deleted directory entries) is only meaningful for a volume image, not for a single file.".into(),
    );

    if !crate::reconstruct_available(inspection.detected) {
        notes.push(format!(
            "{} reconstruction strategies are not implemented in this build; the plan reports that honestly instead of faking a repair.",
            inspection.detected.name().to_uppercase()
        ));
    }

    let feasibility = if validation.valid {
        "already-complete".to_string()
    } else if recs.iter().any(|r| r.applicable && r.method == "structural-reconstruction") {
        "reconstruction-likely".to_string()
    } else if validation.partial && validation.usable_length.unwrap_or(0) > 0 {
        "partial-recovery-likely".to_string()
    } else if validation.findings.iter().any(|f| f.code == "CORRUPT_ZERO_REGION")
        || validation.usable_length.unwrap_or(0) == 0
    {
        "recovery-unlikely".to_string()
    } else {
        "requires-manual-assessment".to_string()
    };

    Plan {
        format: inspection.detected.name().to_string(),
        damage_class: class.to_string(),
        feasibility,
        recommendations: recs,
        notes,
    }
}
