//! Signed, read-only importer used by the Patchy Station desktop app.
fn main()->Result<(),String>{
    let path=std::env::args_os().nth(1).ok_or("missing file")?;
    if std::fs::metadata(&path).map_err(|e|e.to_string())?.len()>64*1024*1024{return Err("action file too large".into());}
    let bytes=std::fs::read(path).map_err(|e|e.to_string())?;
    let a=photocraft_engine_core::atn_cmds::import(&bytes)?;
    println!("{}",serde_json::json!({"set":a.set,"actions":a.actions,"keys":a.function_keys,"unsupported":a.unsupported,"warnings":a.warnings}));
    Ok(())
}
