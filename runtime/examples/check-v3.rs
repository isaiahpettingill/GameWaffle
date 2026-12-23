use gamewaffle_runtime::{Input, Runtime};
fn main() -> Result<(), String> {
    let path=std::env::args().nth(1).ok_or("Specify V3 test cartridge")?;
    let bytes=std::fs::read(path).map_err(|e|e.to_string())?;
    let mut engine=Runtime::from_cartridge(&bytes,None)?;
    engine.step_inputs([Input::default();4])?;
    assert_eq!(engine.scripted_global("score"),"1");
    let saved=engine.save_game()?;
    let mut restored=Runtime::from_cartridge(&bytes,None)?;
    restored.load_game(&saved)?;
    for _ in 0..5 { engine.step_inputs([Input::default();4])?; restored.step_inputs([Input::default();4])?; }
    // The next wait is inside a procedure with string and real parameters.
    let procedure_save=restored.save_game()?;
    let mut restored=Runtime::from_cartridge(&bytes,None)?;
    restored.load_game(&procedure_save)?;
    for _ in 0..7 {
        engine.step_inputs([Input::default();4])?;
        restored.step_inputs([Input::default();4])?;
        // Reload on every tick, including the suspended instance method after
        // the previous inventory item was removed by another event.
        let snapshot=restored.save_game()?;
        restored=Runtime::from_cartridge(&bytes,None)?;
        restored.load_game(&snapshot)?;
    }
    assert_eq!(engine.scripted_global("score"),"3");
    assert_eq!(restored.scripted_global("score"),"3");
    assert_eq!(restored.scripted_global("text.message"),"Ready");
    assert_eq!(restored.scripted_global("range_total"),"8");
    assert_ne!(restored.scripted_global("iterator_id"),"0");
    assert_eq!(restored.scripted_global("instance_result"),"17");
    assert_eq!(restored.scripted_global("recursive_result"),"102");
    assert_eq!(engine.save_game()?,restored.save_game()?);
    println!("Native V3 cartridge execution and save/restore passed");
    Ok(())
}
