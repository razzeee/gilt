use gilt::{syntax, web};
use std::{fs, process::Command};

#[test]
fn views_only_write_typed_dom_properties() {
    let program =
        syntax::parse("fn enabled(x:bool)->bool { x } fn choice(x:u8)->u8 { x }").unwrap();
    for bad in [
        "view x = unknown hidden;",
        "view enabled = enabled hidden;",
        "view x = choice hidden;",
        "view x = enabled innerHTML;",
        "view x = enabled text [\"yes\"];",
        "view x = choice aria_sort [\"bad\"];",
        "view x = enabled hidden; view x = enabled hidden;",
    ] {
        assert!(web::views(&program, bad).is_err(), "{bad}");
    }
    let js=web::views(&program,r#"view message = choice text ["</script>", "ok"]; view toggle = enabled hidden; view select = enabled aria_pressed;"#).unwrap();
    assert!(!js.contains("</script>"));
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("view.mjs"), web::emit(&program) + &js).unwrap();
    let result = Command::new("node")
        .current_dir(d.path())
        .args([
            "--input-type=module",
            "-e",
            r#"
        import {message,toggle,select} from './view.mjs';
        import assert from 'node:assert/strict';
        const node={setAttribute(k,v){this[k]=v}};
        message(node,0n);
        assert.equal(node.textContent,'</script>');
        assert.throws(()=>message(node,2n),RangeError);
        assert.throws(()=>message(node,1),TypeError);
        assert.throws(()=>message(node),TypeError);
        assert.equal(node.textContent,'</script>');
        toggle(node,false); select(node,true);
        assert.equal(node.hidden,false);
        assert.equal(node['aria-pressed'],'true');
    "#,
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
