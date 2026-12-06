wit_bindgen::generate!({ path: "wit", world: "importer-plugin" });

use std::io::{self, Write};

use craft::plugin::types::{FieldFailure, PluginError};
use craft::plugin::{control, design, source};
use exports::craft::plugin::importer::Guest;
use serde_json::{json, Value};
use xtopen_core::{
    dumps_step_with_warnings, parse_and_extract_brep, StepOptions, StepSchema, StepUnits, XtError,
};

const IO_CHUNK_BYTES: usize = 1 << 20;

struct Importer;

impl Guest for Importer {
    fn import_file(
        _entry: String,
        file: source::FileInfo,
        options: String,
    ) -> Result<String, PluginError> {
        if file.size == 0 {
            return Err(invalid("file", "input Parasolid file is empty"));
        }

        let opts = parse_options(&options)?;
        let file_size = usize::try_from(file.size).map_err(|_| {
            PluginError::LimitExceeded(format!(
                "input size ({} bytes) exceeds 32-bit WebAssembly address space",
                file.size
            ))
        })?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(file_size).map_err(|e| {
            PluginError::LimitExceeded(format!(
                "failed to reserve {file_size} bytes for input file: {e}"
            ))
        })?;
        while (bytes.len() as u64) < file.size {
            if control::cancelled() {
                return Err(PluginError::Cancelled);
            }
            let chunk = source::read("", bytes.len() as u64, IO_CHUNK_BYTES as u32)?;
            if chunk.is_empty() {
                break;
            }
            bytes.extend_from_slice(&chunk);
        }

        if bytes.is_empty() {
            return Err(invalid("file", "input Parasolid file is empty"));
        }

        let mut step_opts = opts;
        step_opts.name = strip_ext(&file.name);

        let mut model = parse_and_extract_brep(&bytes).map_err(|err| match err {
            XtError::InvalidInput(msg) => invalid("file", msg),
            XtError::Unsupported(msg) => PluginError::Unsupported(msg),
        })?;
        drop(bytes);

        if model.faces.is_empty() {
            return Err(PluginError::Unsupported(
                "Parasolid file contains no B-rep faces to import".into(),
            ));
        }
        if control::cancelled() {
            return Err(PluginError::Cancelled);
        }

        let (step, step_warnings) = dumps_step_with_warnings(&model, &step_opts);
        let bodies = model.bodies.len();
        let assemblies = model.assemblies.len();
        let instances = model.instances.len();
        let faces = model.faces.len();
        let edges = model.edges.len();
        let format_kind = std::mem::take(&mut model.header.format_kind);
        let mut warnings = std::mem::take(&mut model.warnings);
        warnings.extend(step_warnings);
        drop(model);

        let mut writer = DesignWriter::new();
        writer
            .write_all(
                br#"{"format":"solidcraft/67","name":"","units":"mm","params":[],"features":[{"id":1,"name":"Import1","suppressed":false,"body_names":[],"param_names":[],"type":"import","file":"#,
            )
            .map_err(|e| writer.take_error_or(e))?;
        write_json_str(&mut writer, &file.name)?;
        writer
            .write_all(br#","step":"#)
            .map_err(|e| writer.take_error_or(e))?;
        write_json_str(&mut writer, &step)?;
        drop(step);
        writer
            .write_all(
                br#"}],"next_id":2,"reserved_body_names":[],"next_component_color_index":0}"#,
            )
            .map_err(|e| writer.take_error_or(e))?;
        writer.finish()?;

        let loss_items: Vec<Value> = warnings
            .iter()
            .map(|w| {
                let title = if w.code == "dropped_face" {
                    "Dropped XT face"
                } else {
                    "Unsupported XT entity substituted"
                };
                json!({
                    "severity": "degraded",
                    "title": title,
                    "subject": w.subject,
                    "message": w.message,
                    "code": w.code
                })
            })
            .collect();

        let summary = if assemblies > 0 && instances > 0 {
            format!(
                "Imported {} assembly/assemblies ({} instances), {} body/bodies, {} faces, {} edges from Parasolid ({})",
                assemblies,
                instances,
                bodies,
                faces,
                edges,
                format_kind
            )
        } else {
            format!(
                "Imported {} body/bodies, {} faces, {} edges from Parasolid ({})",
                bodies, faces, edges, format_kind
            )
        };
        Ok(json!({ "summary": summary, "items": loss_items }).to_string())
    }
}

struct DesignWriter {
    buf: Vec<u8>,
    plugin_err: Option<PluginError>,
}

impl DesignWriter {
    fn new() -> Self {
        Self {
            buf: Vec::with_capacity(IO_CHUNK_BYTES),
            plugin_err: None,
        }
    }

    fn take_error_or(&mut self, err: impl ToString) -> PluginError {
        self.plugin_err
            .take()
            .unwrap_or_else(|| invalid("design", err))
    }

    fn finish(mut self) -> Result<(), PluginError> {
        if let Some(err) = self.plugin_err.take() {
            return Err(err);
        }
        if let Err(err) = self.flush() {
            return Err(self.take_error_or(err));
        }
        Ok(())
    }
}

fn send_host_chunk(plugin_err: &mut Option<PluginError>, chunk: &[u8]) -> io::Result<()> {
    if control::cancelled() {
        *plugin_err = Some(PluginError::Cancelled);
        return Err(io::Error::other("cancelled"));
    }
    if let Err(err) = design::write(chunk) {
        *plugin_err = Some(err);
        return Err(io::Error::other("design::write failed"));
    }
    Ok(())
}

impl Write for DesignWriter {
    fn write(&mut self, mut data: &[u8]) -> io::Result<usize> {
        let total = data.len();
        while !data.is_empty() {
            if self.buf.is_empty() && data.len() >= IO_CHUNK_BYTES {
                send_host_chunk(&mut self.plugin_err, &data[..IO_CHUNK_BYTES])?;
                data = &data[IO_CHUNK_BYTES..];
                continue;
            }
            let take = (IO_CHUNK_BYTES - self.buf.len()).min(data.len());
            self.buf.extend_from_slice(&data[..take]);
            data = &data[take..];
            if self.buf.len() == IO_CHUNK_BYTES {
                send_host_chunk(&mut self.plugin_err, &self.buf)?;
                self.buf.clear();
            }
        }
        Ok(total)
    }

    fn flush(&mut self) -> io::Result<()> {
        if !self.buf.is_empty() {
            send_host_chunk(&mut self.plugin_err, &self.buf)?;
            self.buf.clear();
        }
        Ok(())
    }
}

fn write_json_str(writer: &mut DesignWriter, value: &str) -> Result<(), PluginError> {
    match serde_json::to_writer(&mut *writer, value) {
        Ok(()) => Ok(()),
        Err(err) => Err(writer.take_error_or(err)),
    }
}

fn parse_options(raw: &str) -> Result<StepOptions, PluginError> {
    let mut opts = StepOptions::default();
    if raw.trim().is_empty() {
        return Ok(opts);
    }
    let v: Value = serde_json::from_str(raw).map_err(|e| invalid("options", e))?;
    if let Some(obj) = v.as_object() {
        if let Some(s) = obj.get("schema").and_then(Value::as_str) {
            opts.schema = match s.to_ascii_uppercase().as_str() {
                "AP214" => StepSchema::Ap214,
                "AP242" => StepSchema::Ap242,
                _ => {
                    return Err(PluginError::Unsupported(format!(
                        "Unsupported STEP schema option: {s}"
                    )));
                }
            };
        }
        if let Some(u) = obj.get("units").and_then(Value::as_str) {
            opts.units = match u {
                "mm" => StepUnits::Mm,
                "m" => StepUnits::M,
                _ => {
                    return Err(PluginError::Unsupported(format!(
                        "Unsupported units option: {u}"
                    )));
                }
            };
        }
    }
    Ok(opts)
}

fn strip_ext(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_string(),
        _ => {
            if name.is_empty() {
                "xtopen_model".to_string()
            } else {
                name.to_string()
            }
        }
    }
}

fn invalid(field: &str, reason: impl ToString) -> PluginError {
    PluginError::InvalidInput(FieldFailure {
        field: field.into(),
        reason: reason.to_string(),
    })
}

export!(Importer);
