#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod app;
mod autostart;
mod bridge;
mod model;
mod notebook;
mod paths;
mod window_state;

use slint::ComponentHandle;

use app::App;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;
    window_state::install(&ui);
    let app = App::new(&ui);

    {
        let app = app.clone();
        ui.on_new_note(move || app.borrow_mut().new_note());
    }
    {
        let app = app.clone();
        ui.on_select_note(move |i| app.borrow_mut().select(i.max(0) as usize));
    }
    {
        let app = app.clone();
        ui.on_delete_note(move || app.borrow_mut().delete_note());
    }
    {
        let app = app.clone();
        ui.on_select_filter(move |i| app.borrow_mut().select_filter(i));
    }
    {
        let app = app.clone();
        ui.on_move_note(move |i| app.borrow_mut().move_note(i));
    }
    {
        let app = app.clone();
        ui.on_submit_folder(move |mode, name| app.borrow_mut().submit_folder(mode, &name));
    }
    {
        let app = app.clone();
        ui.on_delete_folder(move || app.borrow_mut().delete_folder());
    }
    {
        let app = app.clone();
        ui.on_close_settings(move || app.borrow_mut().close_settings());
    }
    {
        let app = app.clone();
        ui.on_set_font_size(move |n| app.borrow_mut().set_font_size(n));
    }
    {
        let app = app.clone();
        ui.on_set_notes_dir(move |dir| app.borrow_mut().set_notes_dir(&dir));
    }
    {
        let app = app.clone();
        ui.on_set_autostart(move |enabled| app.borrow_mut().set_autostart(enabled));
    }
    {
        let app = app.clone();
        ui.on_set_line_kind(move |idx, kind, col| app.borrow_mut().set_line_kind(idx, kind, col));
    }
    {
        let app = app.clone();
        ui.on_line_edited(move |i, text, cursor| {
            app.borrow_mut()
                .line_edited(i.max(0) as usize, &text, cursor.max(0) as usize)
        });
    }
    {
        let app = app.clone();
        ui.on_line_key(move |i, key, cursor| {
            app.borrow_mut()
                .line_key(i.max(0) as usize, key, cursor.max(0) as usize)
        });
    }

    {
        let app = app.clone();
        ui.on_note_text(move || app.borrow().note_text().into());
    }

    ui.run()?;
    app.borrow_mut().save();
    Ok(())
}
