//! Presentation-only Unicode case mapping. DOM text and control values stay in the document.
use super::{Budget, Document, NodeId, Result, unsupported};
use icu_casemap::{
    CaseMapper,
    options::{LeadingAdjustment, TitlecaseOptions, TrailingCase},
};
use icu_locale_core::{LanguageIdentifier, Locale};
use std::{fmt, rc::Rc};
use writeable::Writeable;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Case {
    #[default]
    None,
    Upper,
    Lower,
    Capitalize,
    Unsupported,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Transform {
    pub case: Case,
    language: Option<Rc<LanguageIdentifier>>,
}

impl Transform {
    pub fn new(value: &str, doc: &Document, id: NodeId, budget: &mut Budget) -> Result<Self> {
        let case = match value {
            "none" => Case::None,
            "uppercase" => Case::Upper,
            "lowercase" => Case::Lower,
            "capitalize" => Case::Capitalize,
            _ => Case::Unsupported,
        };
        let mut language = None;
        if matches!(case, Case::Upper | Case::Lower | Case::Capitalize) {
            let mut ancestor = Some(id);
            while let Some(node) = ancestor {
                budget.work(1)?;
                if let Some(lang) = doc
                    .attr_ns(node, "http://www.w3.org/XML/1998/namespace", "lang")?
                    .or(doc.attr_ns(node, "", "lang")?)
                {
                    budget.work(lang.len())?;
                    language = Locale::try_from_str(lang)
                        .ok()
                        .map(|locale| Rc::new(locale.id));
                    break;
                }
                ancestor = doc.node(node)?.parent;
            }
        }
        Ok(Self { case, language })
    }

    pub fn write(&self, input: &str, output: &mut Output) -> fmt::Result {
        let mapper = CaseMapper::new();
        let root = LanguageIdentifier::UNKNOWN;
        let language = self.language.as_deref().unwrap_or(&root);
        match self.case {
            Case::Upper => mapper.uppercase(input, language).write_to(output),
            Case::Lower => mapper.lowercase(input, language).write_to(output),
            Case::Capitalize => {
                let mut options = TitlecaseOptions::default();
                options.leading_adjustment = Some(LeadingAdjustment::None);
                options.trailing_case = Some(TrailingCase::Unchanged);
                mapper
                    .titlecase_segment_with_only_case_data(input, language, options)
                    .write_to(output)
            }
            _ => fmt::Write::write_str(output, input),
        }
    }

    pub fn charge_context(&self, text: &str, budget: &mut Budget) -> Result<()> {
        if self.case == Case::Unsupported {
            return Err(unsupported("text-transform value"));
        }
        if self.case == Case::Upper
            && self
                .language
                .as_ref()
                .is_some_and(|l| l.language.as_str() == "el")
        {
            // ICU Greek uppercase can revisit earlier accents for each combining
            // character. Account for the largest sequence it can scan before casing.
            let mut run = 0;
            for c in text.chars() {
                if matches!(c, '\u{0300}'..='\u{036f}') {
                    run += 1;
                    budget.work(run + 2)?;
                } else {
                    run = 0;
                }
            }
        }
        Ok(())
    }
}

pub(super) struct Output {
    pub text: String,
    limit: usize,
}

impl Output {
    pub fn new(size: usize, budget: &Budget) -> Self {
        let limit = super::MAX_WORK.saturating_sub(budget.work);
        Self {
            text: String::with_capacity(size.min(limit)),
            limit,
        }
    }
}

impl fmt::Write for Output {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        if value.len() > self.limit - self.text.len() {
            return Err(fmt::Error);
        }
        self.text.push_str(value);
        Ok(())
    }
}
