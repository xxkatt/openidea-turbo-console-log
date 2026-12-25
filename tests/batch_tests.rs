mod common;

use common::{run, run_with};

#[test]
fn comment_uncomment_and_delete_all_logs() {
    let src = "\
function test() {
  const a = 1;
  console.log(\"🚀 ~ test ~ a: \", a);
  const b = 2;
  // console.log(\"🚀 ~ test ~ b: \", b);
  console.log(\"normal log\", a);
}
";
    let commented = run("comment-all", src, &[(0, 0, 0, 0)]);
    assert_eq!(
        commented,
        "\
function test() {
  const a = 1;
  // console.log(\"🚀 ~ test ~ a: \", a);
  const b = 2;
  // console.log(\"🚀 ~ test ~ b: \", b);
  console.log(\"normal log\", a);
}
"
    );

    let uncommented = run("uncomment-all", &commented, &[(0, 0, 0, 0)]);
    assert_eq!(
        uncommented,
        "\
function test() {
  const a = 1;
  console.log(\"🚀 ~ test ~ a: \", a);
  const b = 2;
  console.log(\"🚀 ~ test ~ b: \", b);
  console.log(\"normal log\", a);
}
"
    );

    let deleted = run("delete-all", src, &[(0, 0, 0, 0)]);
    assert_eq!(
        deleted,
        "\
function test() {
  const a = 1;
  const b = 2;
  console.log(\"normal log\", a);
}
"
    );
}

#[test]
fn preserves_trailing_code_on_same_line_during_batch_edits() {
    let src = "\
let kept = 0;
const value = 1;
console.log(\"🚀 ~ value: \", value); kept += value;
";
    let deleted = run("delete-all", src, &[(0, 0, 0, 0)]);
    assert_eq!(
        deleted,
        "\
let kept = 0;
const value = 1;
kept += value;
"
    );

    let commented = run("comment-all", src, &[(0, 0, 0, 0)]);
    assert_eq!(
        commented,
        "\
let kept = 0;
const value = 1;
/* console.log(\"🚀 ~ value: \", value); */ kept += value;
"
    );

    let uncommented = run("uncomment-all", &commented, &[(0, 0, 0, 0)]);
    assert_eq!(uncommented, src);

    let deleted_after_comment = run("delete-all", &commented, &[(0, 0, 0, 0)]);
    assert_eq!(deleted_after_comment, deleted);
}

#[test]
fn round_trips_inline_log_inside_single_line_function() {
    let original = "function f(value) { return value; }\n";
    let inserted = run("insert", original, &[(0, 28, 0, 28)]);
    assert_eq!(
        inserted,
        "function f(value) { console.log(\"🚀 ~ f ~ value: \", value); return value; }\n"
    );

    let commented = run("comment-all", &inserted, &[(0, 0, 0, 0)]);
    assert_eq!(
        commented,
        "function f(value) { /* console.log(\"🚀 ~ f ~ value: \", value); */ return value; }\n"
    );

    let uncommented = run("uncomment-all", &commented, &[(0, 0, 0, 0)]);
    assert_eq!(uncommented, inserted);

    let deleted = run("delete-all", &inserted, &[(0, 0, 0, 0)]);
    assert_eq!(deleted, original);

    let deleted_from_commented = run("delete-all", &commented, &[(0, 0, 0, 0)]);
    assert_eq!(deleted_from_commented, original);
}

#[test]
fn skips_chained_or_trailing_line_comment_mixed_statements() {
    let chained = "console.log(\"🚀 ~ value: \", value) && (kept += value);\n";
    assert_eq!(run("delete-all", chained, &[(0, 0, 0, 0)]), chained);
    assert_eq!(run("comment-all", chained, &[(0, 0, 0, 0)]), chained);

    let commented_mixed = "// console.log(\"🚀 ~ value: \", value); kept += value;\n";
    assert_eq!(
        run("uncomment-all", commented_mixed, &[(0, 0, 0, 0)]),
        commented_mixed
    );
    assert_eq!(
        run("delete-all", commented_mixed, &[(0, 0, 0, 0)]),
        commented_mixed
    );
}

#[test]
fn excludes_multiline_template_literal_and_block_comments_from_batch_edits() {
    let src = "\
const snippet = `
console.log(\"🚀 ~ sample\", value);
// console.log(\"🚀 ~ sample-comment\", value);
`;
/*
console.log(\"🚀 ~ in-block-comment\", value);
// console.log(\"🚀 ~ in-block-comment-2\", value);
*/
const re = /`/;
console.log(\"🚀 ~ real: \", value);
";
    let commented = run("comment-all", src, &[(0, 0, 0, 0)]);
    assert_eq!(
        commented,
        "\
const snippet = `
console.log(\"🚀 ~ sample\", value);
// console.log(\"🚀 ~ sample-comment\", value);
`;
/*
console.log(\"🚀 ~ in-block-comment\", value);
// console.log(\"🚀 ~ in-block-comment-2\", value);
*/
const re = /`/;
// console.log(\"🚀 ~ real: \", value);
"
    );

    let uncommented = run("uncomment-all", &commented, &[(0, 0, 0, 0)]);
    assert_eq!(uncommented, src);

    let deleted = run("delete-all", src, &[(0, 0, 0, 0)]);
    assert_eq!(
        deleted,
        "\
const snippet = `
console.log(\"🚀 ~ sample\", value);
// console.log(\"🚀 ~ sample-comment\", value);
`;
/*
console.log(\"🚀 ~ in-block-comment\", value);
// console.log(\"🚀 ~ in-block-comment-2\", value);
*/
const re = /`/;
"
    );
}

#[test]
fn handles_template_interpolation_and_vue_script_regions() {
    let vue = "\
<template>
  <pre>
console.log(\"🚀 ~ in-template: \", value);
// console.log(\"🚀 ~ in-template-2: \", value);
  </pre>
</template>
<script setup lang=\"ts\">
const value = 1;
console.log(\"🚀 ~ value: \", value);
const msg = `${(() => {
  console.log(\"🚀 ~ inner: \", value);
  return value;
})()}`;
</script>
";
    let deleted = run_with(
        "/project/App.vue",
        "vue",
        "delete-all",
        vue,
        &[(0, 0, 0, 0)],
    );
    assert_eq!(
        deleted,
        "\
<template>
  <pre>
console.log(\"🚀 ~ in-template: \", value);
// console.log(\"🚀 ~ in-template-2: \", value);
  </pre>
</template>
<script setup lang=\"ts\">
const value = 1;
const msg = `${(() => {
  return value;
})()}`;
</script>
"
    );
}

#[test]
fn handles_crlf_and_unicode_identifiers() {
    let src = "const 数量 = 1;\r\nconsole.log(\"🚀 ~ 数量: \", 数量);\r\nreturn 数量;\r\n";
    let deleted = run("delete-all", src, &[(0, 0, 0, 0)]);
    assert_eq!(deleted, "const 数量 = 1;\r\nreturn 数量;\r\n");
}
