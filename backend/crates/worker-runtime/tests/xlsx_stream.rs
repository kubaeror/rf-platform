//! Streaming XLSX reader: generated workbook with shared strings, numbers,
//! booleans, a date serial and sparse cells.

use std::io::Cursor;

use rust_xlsxwriter::Workbook as XlsxWriter;
use worker_runtime::xlsx_stream::{Cell, Workbook};

fn fixture() -> Vec<u8> {
    let mut workbook = XlsxWriter::new();

    let wpisy = workbook.add_worksheet();
    wpisy.set_name("Wpisy").unwrap();
    wpisy.write_string(0, 0, "Nr kolejny wpisu").unwrap();
    wpisy.write_string(0, 1, "Nazwa Podmiotu").unwrap();
    wpisy.write_string(0, 2, "Data dokonania wpisu").unwrap();
    wpisy
        .write_string(1, 0, "pierwszy & <tag> \"cudzysłów\"")
        .unwrap();
    wpisy.write_string(1, 2, "wartość").unwrap();
    wpisy.write_number(2, 0, 3692).unwrap();
    wpisy.write_number(2, 1, 42566).unwrap();
    wpisy.write_boolean(2, 3, true).unwrap();
    wpisy.write_string(3, 2, "tylko trzecia kolumna").unwrap();
    wpisy.write_string(4, 0, "shared").unwrap();
    wpisy.write_string(5, 0, "shared").unwrap();

    let warunki = workbook.add_worksheet();
    warunki.set_name("Warunki wykorzystania").unwrap();
    warunki.write_string(0, 0, "Nr alternatywny").unwrap();
    warunki.write_string(0, 1, "Numer operatora").unwrap();
    warunki.write_string(0, 2, "Dł geogr.").unwrap();
    warunki.write_string(1, 0, "REJ/4/0659/1/16").unwrap();
    warunki.write_number(1, 1, 4).unwrap();
    warunki.write_number(1, 2, 195949).unwrap();

    workbook.save_to_buffer().unwrap()
}

#[test]
fn streams_generated_workbook() {
    let mut workbook = Workbook::open(Cursor::new(fixture())).unwrap();
    assert_eq!(
        workbook.sheet_names().collect::<Vec<_>>(),
        ["Wpisy", "Warunki wykorzystania"]
    );

    let mut rows = Vec::new();
    workbook
        .for_each_row("Wpisy", |index, cells| {
            rows.push((index, cells));
            Ok(())
        })
        .unwrap();

    assert_eq!(rows.len(), 6, "{rows:#?}");
    assert_eq!(rows[0].0, 1);
    assert_eq!(
        rows[0].1,
        vec![
            Cell::Text("Nr kolejny wpisu".to_string()),
            Cell::Text("Nazwa Podmiotu".to_string()),
            Cell::Text("Data dokonania wpisu".to_string()),
        ]
    );

    assert_eq!(
        rows[1].1,
        vec![
            Cell::Text("pierwszy & <tag> \"cudzysłów\"".to_string()),
            Cell::Empty,
            Cell::Text("wartość".to_string()),
        ],
        "missing cells become Empty and XML entities are decoded"
    );

    assert_eq!(
        rows[2].1,
        vec![
            Cell::Number(3692.0),
            Cell::Number(42566.0),
            Cell::Empty,
            Cell::Bool(true),
        ]
    );

    assert_eq!(
        rows[3].1,
        vec![
            Cell::Empty,
            Cell::Empty,
            Cell::Text("tylko trzecia kolumna".to_string()),
        ]
    );
    assert_eq!(rows[4].1, vec![Cell::Text("shared".to_string())]);
    assert_eq!(rows[5].1, vec![Cell::Text("shared".to_string())]);
}

#[test]
fn exposes_cell_accessors() {
    let mut workbook = Workbook::open(Cursor::new(fixture())).unwrap();
    let mut cells = Vec::new();
    workbook
        .for_each_row("Wpisy", |index, row| {
            if index == 3 {
                cells = row;
            }
            Ok(())
        })
        .unwrap();

    assert_eq!(cells[0].as_i64(), Some(3692));
    assert_eq!(cells[0].as_f64(), Some(3692.0));
    assert_eq!(cells[0].as_text().as_deref(), Some("3692"));
    assert_eq!(Cell::Empty.as_text(), None);
    assert_eq!(Cell::Bool(true).as_text().as_deref(), Some("true"));
    assert_eq!(Cell::Text("12".to_string()).as_i64(), Some(12));
}
