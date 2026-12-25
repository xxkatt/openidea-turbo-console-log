mod common;

use common::{run, run_with};

#[test]
fn inserts_inside_named_function_with_cursor_on_var() {
    let src = "\
function genParams(input: any) {
  const genParams = build(input);
  return genParams;
}
";
    let out = run("insert", src, &[(1, 10, 1, 10)]);
    assert_eq!(
        out,
        "\
function genParams(input: any) {
  const genParams = build(input);
  console.log(\"🚀 ~ genParams ~ genParams: \", genParams);
  return genParams;
}
"
    );
}

#[test]
fn inserts_inside_arrow_function() {
    let src = "\
const fetchList = async (query: string) => {
  const res = await api.get(query);
};
";
    let out = run("insert", src, &[(1, 8, 1, 11)]);
    assert_eq!(
        out,
        "\
const fetchList = async (query: string) => {
  const res = await api.get(query);
  console.log(\"🚀 ~ fetchList ~ res: \", res);
};
"
    );
}

#[test]
fn inserts_for_function_parameter_inside_body() {
    let src = "\
function handleSubmit(genParams: Record<string, any>) {
  doWork(genParams);
}
";
    let out = run("insert", src, &[(0, 24, 0, 24)]);
    assert_eq!(
        out,
        "\
function handleSubmit(genParams: Record<string, any>) {
  console.log(\"🚀 ~ handleSubmit ~ genParams: \", genParams);
  doWork(genParams);
}
"
    );
}

#[test]
fn inserts_inside_single_line_function_on_param_and_body_value() {
    let src = "function f(value) { return value; }\n";
    let expected =
        "function f(value) { console.log(\"🚀 ~ f ~ value: \", value); return value; }\n";

    // Cursor on parameter `value` (col 13)
    assert_eq!(run("insert", src, &[(0, 13, 0, 13)]), expected);
    // Cursor on `value` inside `return value;` (col 28)
    assert_eq!(run("insert", src, &[(0, 28, 0, 28)]), expected);
    // Selection on `value` inside `return value;`
    assert_eq!(run("insert", src, &[(0, 27, 0, 32)]), expected);

    // Compact body without space after `{`, and empty body `{}`
    let compact = "function f(value) {return value;}\n";
    assert_eq!(
        run("insert", compact, &[(0, 13, 0, 13)]),
        "function f(value) { console.log(\"🚀 ~ f ~ value: \", value); return value;}\n"
    );
    assert_eq!(
        run("insert", compact, &[(0, 28, 0, 28)]),
        "function f(value) {console.log(\"🚀 ~ f ~ value: \", value); return value;}\n"
    );
    let empty = "function f(value) {}\n";
    assert_eq!(
        run("insert", empty, &[(0, 13, 0, 13)]),
        "function f(value) { console.log(\"🚀 ~ f ~ value: \", value); }\n"
    );
}

#[test]
fn inserts_inside_single_line_multi_statement_function_body() {
    let src = "function f(value) { const x = value + 1; return x; }\n";

    // Cursor on `x` in `const x = value + 1;` -> after that statement, before `return x;`
    assert_eq!(
        run("insert", src, &[(0, 26, 0, 26)]),
        "function f(value) { const x = value + 1; console.log(\"🚀 ~ f ~ x: \", x); return x; }\n"
    );
    // Cursor on `x` in `return x;` -> before `return x;`
    assert_eq!(
        run("insert", src, &[(0, 48, 0, 48)]),
        "function f(value) { const x = value + 1; console.log(\"🚀 ~ f ~ x: \", x); return x; }\n"
    );

    // Statement without trailing semicolon before `}`
    let no_semi = "function f(value) { use(value) }\n";
    assert_eq!(
        run("insert", no_semi, &[(0, 25, 0, 25)]),
        "function f(value) { use(value); console.log(\"🚀 ~ f ~ value: \", value); }\n"
    );
}

#[test]
fn inserts_inside_single_line_arrow_and_control_block() {
    let arrow = "const f = (value) => { return value; };\n";
    let expected =
        "const f = (value) => { console.log(\"🚀 ~ f ~ value: \", value); return value; };\n";
    assert_eq!(run("insert", arrow, &[(0, 13, 0, 13)]), expected);
    assert_eq!(run("insert", arrow, &[(0, 32, 0, 32)]), expected);

    let loop_src = "for (const item of items) { use(item); }\n";
    assert_eq!(
        run("insert", loop_src, &[(0, 13, 0, 13)]),
        "for (const item of items) { console.log(\"🚀 ~ item: \", item); use(item); }\n"
    );
    assert_eq!(
        run("insert", loop_src, &[(0, 33, 0, 33)]),
        "for (const item of items) { use(item); console.log(\"🚀 ~ item: \", item); }\n"
    );
}

#[test]
fn inserts_inside_callback_arrow_and_anonymous_function_bodies() {
    let then_src = "\
function load() {
  fetchData().then((res) => {
    render(res);
  });
}
";
    assert_eq!(
        run("insert", then_src, &[(1, 21, 1, 21)]),
        "\
function load() {
  fetchData().then((res) => {
    console.log(\"🚀 ~ load ~ res: \", res);
    render(res);
  });
}
"
    );

    let event_src = "\
this.chat.addEventListener(\"afterTagCheck\", (tag, prefix) => {
  handle(tag);
});
";
    assert_eq!(
        run("insert", event_src, &[(0, 46, 0, 46)]),
        "\
this.chat.addEventListener(\"afterTagCheck\", (tag, prefix) => {
  console.log(\"🚀 ~ tag: \", tag);
  handle(tag);
});
"
    );

    // Single-line callback arrow (cursor on param `row` and cursor on `row.id` in body)
    let map_src = "const ids = list.map(row => { return row.id; });\n";
    assert_eq!(
        run("insert", map_src, &[(0, 22, 0, 22)]),
        "const ids = list.map(row => { console.log(\"🚀 ~ row: \", row); return row.id; });\n"
    );
    assert_eq!(
        run("insert", map_src, &[(0, 42, 0, 42)]),
        "const ids = list.map(row => { console.log(\"🚀 ~ row.id: \", row.id); return row.id; });\n"
    );
    // Cursor on outer `ids` still logs `ids` after the statement
    assert_eq!(
        run("insert", map_src, &[(0, 7, 0, 7)]),
        "\
const ids = list.map(row => { return row.id; });
console.log(\"🚀 ~ ids: \", ids);
"
    );

    // Anonymous `function(item) { ... }` callback
    let anon_fn = "items.forEach(function(item) { use(item); });\n";
    assert_eq!(
        run("insert", anon_fn, &[(0, 24, 0, 24)]),
        "items.forEach(function(item) { console.log(\"🚀 ~ item: \", item); use(item); });\n"
    );
}

#[test]
fn skips_expression_body_arrow_functions_conservatively() {
    let expr_arrow = "const f = (value) => value + 1;\n";
    // Cursor on param `value` -> skipped
    assert_eq!(run("insert", expr_arrow, &[(0, 12, 0, 12)]), expr_arrow);
    // Cursor on body `value` -> skipped
    assert_eq!(run("insert", expr_arrow, &[(0, 23, 0, 23)]), expr_arrow);
    // Cursor on outer variable `f` -> still logs `f`
    assert_eq!(
        run("insert", expr_arrow, &[(0, 6, 0, 6)]),
        "\
const f = (value) => value + 1;
console.log(\"🚀 ~ f: \", f);
"
    );

    let obj_expr_arrow = "const f = (value) => ({ value });\n";
    assert_eq!(
        run("insert", obj_expr_arrow, &[(0, 12, 0, 12)]),
        obj_expr_arrow
    );
    assert_eq!(
        run("insert", obj_expr_arrow, &[(0, 25, 0, 25)]),
        obj_expr_arrow
    );

    let map_expr = "const ids = list.map(row => row.id);\n";
    assert_eq!(run("insert", map_expr, &[(0, 22, 0, 22)]), map_expr);
    assert_eq!(run("insert", map_expr, &[(0, 33, 0, 33)]), map_expr);
    assert_eq!(
        run("insert", map_expr, &[(0, 7, 0, 7)]),
        "\
const ids = list.map(row => row.id);
console.log(\"🚀 ~ ids: \", ids);
"
    );
}

#[test]
fn inserts_after_call_when_cursor_is_inside_object_literal_argument() {
    let single = "getRagCategoryId({ id: this.selectNode.id });\n";
    assert_eq!(
        run("insert", single, &[(0, 40, 0, 40)]),
        "\
getRagCategoryId({ id: this.selectNode.id });
console.log(\"🚀 ~ this.selectNode.id: \", this.selectNode.id);
"
    );

    let multi = "\
function fetchCat() {
  getRagCategoryId({
    id: this.selectNode.id,
  });
}
";
    assert_eq!(
        run("insert", multi, &[(2, 25, 2, 25)]),
        "\
function fetchCat() {
  getRagCategoryId({
    id: this.selectNode.id,
  });
  console.log(\"🚀 ~ fetchCat ~ this.selectNode.id: \", this.selectNode.id);
}
"
    );
}

#[test]
fn handles_semicolonless_previous_line_before_arrow_function() {
    let src = "\
const a = 1
const f = (value) => {
  return value
}
";
    assert_eq!(
        run("insert", src, &[(1, 12, 1, 12)]),
        "\
const a = 1
const f = (value) => {
  console.log(\"🚀 ~ f ~ value: \", value);
  return value
}
"
    );
}

#[test]
fn handles_switch_case_and_do_while() {
    let sw = "\
function check(status: string) {
  switch (status) {
    case PENDING:
      handle(status);
      break;
  }
}
";
    // Cursor on `status` in `switch (status) {` -> insert BEFORE switch
    assert_eq!(
        run("insert", sw, &[(1, 12, 1, 12)]),
        "\
function check(status: string) {
  console.log(\"🚀 ~ check ~ status: \", status);
  switch (status) {
    case PENDING:
      handle(status);
      break;
  }
}
"
    );
    // Cursor on `PENDING` in `case PENDING:` -> insert inside case branch
    assert_eq!(
        run("insert", sw, &[(2, 11, 2, 11)]),
        "\
function check(status: string) {
  switch (status) {
    case PENDING:
      console.log(\"🚀 ~ check ~ PENDING: \", PENDING);
      handle(status);
      break;
  }
}
"
    );
}

#[test]
fn inserts_after_multiline_object_statement() {
    let src = "\
function build() {
  const genParams = {
    page: 1,
    size: 20,
  };
  return genParams;
}
";
    let out = run("insert", src, &[(1, 10, 1, 10)]);
    assert_eq!(
        out,
        "\
function build() {
  const genParams = {
    page: 1,
    size: 20,
  };
  console.log(\"🚀 ~ build ~ genParams: \", genParams);
  return genParams;
}
"
    );
}

#[test]
fn inserts_after_multiline_destructuring() {
    let src = "\
function render(props: any) {
  const {
    genParams,
    other,
  } = props;
}
";
    let out = run("insert", src, &[(2, 6, 2, 6)]);
    assert_eq!(
        out,
        "\
function render(props: any) {
  const {
    genParams,
    other,
  } = props;
  console.log(\"🚀 ~ render ~ genParams: \", genParams);
}
"
    );
}

#[test]
fn inserts_before_return_statement() {
    let src = "\
function calc(a: number) {
  return a;
}
";
    let out = run("insert", src, &[(1, 9, 1, 10)]);
    assert_eq!(
        out,
        "\
function calc(a: number) {
  console.log(\"🚀 ~ calc ~ a: \", a);
  return a;
}
"
    );
}

#[test]
fn skips_if_block_and_finds_outer_method() {
    let src = "\
class UserService {
  async loadUser(id: string): Promise<void> {
    if (id) {
      const profile = await getProfile(id);
    }
  }
}
";
    let out = run("insert", src, &[(3, 14, 3, 14)]);
    assert_eq!(
        out,
        "\
class UserService {
  async loadUser(id: string): Promise<void> {
    if (id) {
      const profile = await getProfile(id);
      console.log(\"🚀 ~ loadUser ~ profile: \", profile);
    }
  }
}
"
    );
}

#[test]
fn works_in_vue_script_and_skips_vue_template() {
    let src = "\
<template>
  <div>{{ genParams }}</div>
</template>
<script setup lang=\"ts\">
const genParams = ref({ page: 1 });
</script>
";
    // Cursor in `<template>` is safely skipped
    assert_eq!(
        run_with("/project/App.vue", "vue", "insert", src, &[(1, 12, 1, 12)]),
        src
    );
    // Cursor in `<script setup>` works normally
    assert_eq!(
        run_with("/project/App.vue", "vue", "insert", src, &[(4, 8, 4, 8)]),
        "\
<template>
  <div>{{ genParams }}</div>
</template>
<script setup lang=\"ts\">
const genParams = ref({ page: 1 });
console.log(\"🚀 ~ genParams: \", genParams);
</script>
"
    );
}

#[test]
fn extracts_member_and_indexed_expressions_under_cursor() {
    let src = "\
function check(res: any) {
  const ok = res?.data.total > 0;
  const first = res?.list[0].name;
  const item = items[i];
}
";
    assert_eq!(
        run("insert", src, &[(1, 24, 1, 24)]),
        "\
function check(res: any) {
  const ok = res?.data.total > 0;
  console.log(\"🚀 ~ check ~ res?.data.total: \", res?.data.total);
  const first = res?.list[0].name;
  const item = items[i];
}
"
    );
    assert_eq!(
        run("insert", src, &[(2, 30, 2, 30)]),
        "\
function check(res: any) {
  const ok = res?.data.total > 0;
  const first = res?.list[0].name;
  console.log(\"🚀 ~ check ~ res?.list[0].name: \", res?.list[0].name);
  const item = items[i];
}
"
    );
    // Cursor right on `]` of `items[i]`
    assert_eq!(
        run("insert", src, &[(3, 22, 3, 22)]),
        "\
function check(res: any) {
  const ok = res?.data.total > 0;
  const first = res?.list[0].name;
  const item = items[i];
  console.log(\"🚀 ~ check ~ items[i]: \", items[i]);
}
"
    );
}

#[test]
fn handles_vue_options_method_and_eol_cursor() {
    let src = "\
export default {
  methods: {
    genParams() {
      const payload = buildPayload();
    }
  }
}
";
    let out = run("insert", src, &[(3, 37, 3, 37)]);
    assert_eq!(
        out,
        "\
export default {
  methods: {
    genParams() {
      const payload = buildPayload();
      console.log(\"🚀 ~ genParams ~ payload: \", payload);
    }
  }
}
"
    );
}

#[test]
fn supports_multi_cursor_and_quoted_expression() {
    let src = "\
function run(obj: any) {
  const a = obj[\"key\"];
  const b = 2;
}
";
    let out = run("insert", src, &[(1, 12, 1, 22), (2, 8, 2, 9)]);
    assert_eq!(
        out,
        "\
function run(obj: any) {
  const a = obj[\"key\"];
  console.log(\"🚀 ~ run ~ obj[\\\"key\\\"]: \", obj[\"key\"]);
  const b = 2;
  console.log(\"🚀 ~ run ~ b: \", b);
}
"
    );
}
