//! Cheat Engine `.CT` table adapter.
//!
//! `.CT` is XML. We enumerate every entry and parse only the subset that is a
//! pure Auto Assembler AOB injection — no Lua, no `alloc`, no code-cave. Those
//! entries are handed to Cheat Engine itself via the companion launcher. This
//! module never executes anything (REA §3.2).

use crate::error::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CtEntry {
    pub description: String,
    pub has_script: bool,
    pub aob_scan: bool,
    pub needs_lua: bool,
    pub needs_alloc: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CtTable {
    pub entries: Vec<CtEntry>,
    /// True when at least one entry cannot be driven natively and must be opened
    /// in Cheat Engine.
    pub requires_cheat_engine: bool,
}

fn unquote(raw: &str) -> String {
    let t = raw.trim();
    let t = t.strip_prefix('"').unwrap_or(t);
    let t = t.strip_suffix('"').unwrap_or(t);
    t.replace("\"\"", "\"")
}

/// Extract every `<Description>"…"</Description>` in document order.
fn descriptions(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<Description>") {
        let after = &rest[start + "<Description>".len()..];
        let Some(end) = after.find("</Description>") else {
            break;
        };
        let d = unquote(&after[..end]);
        if !d.is_empty() {
            out.push(d);
        }
        rest = &after[end + "</Description>".len()..];
    }
    out
}

fn script_blocks(xml: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<AssemblerScript>") {
        let after = &rest[start + "<AssemblerScript>".len()..];
        let Some(end) = after.find("</AssemblerScript>") else {
            break;
        };
        out.push(&after[..end]);
        rest = &after[end + "</AssemblerScript>".len()..];
    }
    out
}

/// Split the document into `<CheatEntry>` blocks, in order.
fn cheat_entry_blocks(xml: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<CheatEntry>") {
        let after = &rest[start + "<CheatEntry>".len()..];
        let Some(end) = after.find("</CheatEntry>") else {
            break;
        };
        out.push(&after[..end]);
        rest = &after[end + "</CheatEntry>".len()..];
    }
    out
}

pub fn parse_ct(xml: &str) -> Result<CtTable> {
    let blocks = cheat_entry_blocks(xml);
    let names = descriptions(xml);
    let scripts = script_blocks(xml);

    let mut entries = Vec::new();
    if blocks.is_empty() {
        // Fall back to the flat lists — some hand-written tables omit <CheatEntry>.
        for (i, name) in names.iter().enumerate() {
            let script = scripts.get(i).copied().unwrap_or("");
            let lower = script.to_ascii_lowercase();
            entries.push(CtEntry {
                description: name.clone(),
                has_script: !script.trim().is_empty(),
                aob_scan: lower.contains("aobscan"),
                needs_lua: false,
                needs_alloc: lower.contains("alloc(") || lower.contains("createthread("),
            });
        }
    } else {
        for block in &blocks {
            let name = descriptions(block)
                .into_iter()
                .next()
                .unwrap_or_else(|| "Unnamed entry".to_string());
            let script = script_blocks(block)
                .into_iter()
                .next()
                .unwrap_or_default();
            let lower = script.to_ascii_lowercase();
            entries.push(CtEntry {
                description: name,
                has_script: !script.trim().is_empty(),
                aob_scan: lower.contains("aobscan"),
                needs_lua: false,
                needs_alloc: lower.contains("alloc(") || lower.contains("createthread("),
            });
        }
        // Lua lives outside the assembler scripts, at table level.
        if xml.contains("<LuaScript") {
            for e in entries.iter_mut() {
                e.needs_lua = true;
            }
        }
    }

    let requires_cheat_engine = xml.contains("<LuaScript")
        || entries
            .iter()
            .any(|e| e.needs_lua || e.needs_alloc || (e.has_script && !e.aob_scan));

    Ok(CtTable {
        entries,
        requires_cheat_engine,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMPLE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<CheatTable>
  <CheatEntries>
    <CheatEntry>
      <ID>12</ID>
      <Description>"Infinite Health"</Description>
      <VariableType>Auto Assembler Script</VariableType>
      <AssemblerScript>[ENABLE]
      aobscanmodule(health,$process,48 8B 05 ?? ?? ?? ??)
      health+3:
      mov [rax],#100
      [DISABLE]
      </AssemblerScript>
    </CheatEntry>
    <CheatEntry>
      <ID>13</ID>
      <Description>"Max Gold"</Description>
      <AssemblerScript>[ENABLE]
      aobscanmodule(gold,$process,48 89 5F 08)
      </AssemblerScript>
    </CheatEntry>
  </CheatEntries>
</CheatTable>"#;

    const CAVE: &str = r#"<CheatTable>
  <CheatEntries>
    <CheatEntry>
      <Description>"Code cave hook"</Description>
      <AssemblerScript>[ENABLE]
      alloc(newmem,2048,"game.exe"+1234)
      </AssemblerScript>
    </CheatEntry>
  </CheatEntries>
</CheatTable>"#;

    #[test]
    fn enumerates_entries_with_aob_flag() {
        let t = parse_ct(SIMPLE).expect("ct parses");
        assert_eq!(t.entries.len(), 2);
        assert_eq!(t.entries[0].description, "Infinite Health");
        assert!(t.entries[0].aob_scan);
        assert!(!t.requires_cheat_engine, "pure AOB entries stay native");
    }

    #[test]
    fn flags_code_caves_for_cheat_engine() {
        let t = parse_ct(CAVE).unwrap();
        assert!(t.entries[0].needs_alloc);
        assert!(t.requires_cheat_engine);
    }

    #[test]
    fn rejects_nothing_silently_on_empty_input() {
        let t = parse_ct("<CheatTable/>").unwrap();
        assert!(t.entries.is_empty());
        assert!(!t.requires_cheat_engine);
    }
}
