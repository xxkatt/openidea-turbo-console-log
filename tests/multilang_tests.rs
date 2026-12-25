mod common;

use common::run_with;

// ===========================================================================
// Unsupported file types & language detection fallback
// ===========================================================================

#[test]
fn unsupported_languages_silently_no_op() {
    let md = "# Heading\nconst x = 1;\nconsole.log(\"🚀 ~ x: \", x);\n";
    for cmd in ["insert", "comment-all", "uncomment-all", "delete-all"] {
        assert_eq!(run_with("/project/README.md", "markdown", cmd, md, &[(1, 7, 1, 7)]), md);
    }

    let json = "{\n  \"name\": \"demo\"\n}\n";
    assert_eq!(
        run_with("/project/package.json", "json", "insert", json, &[(1, 4, 1, 8)]),
        json
    );

    let go_mod = "module example.com/demo\n\ngo 1.22\n";
    assert_eq!(
        run_with("/project/go.mod", "go-mod", "insert", go_mod, &[(0, 10, 0, 10)]),
        go_mod
    );
}

#[test]
fn detects_language_from_file_extension_when_language_id_is_empty() {
    let py = "def greet(name):\n    return name\n";
    assert_eq!(
        run_with("/project/app.py", "", "insert", py, &[(1, 12, 1, 12)]),
        "def greet(name):\n    print(\"🚀 ~ greet ~ name:\", name)\n    return name\n"
    );

    let rs = "fn double(n: i32) -> i32 {\n    let res = n * 2;\n    res\n}\n";
    assert_eq!(
        run_with("/project/main.rs", "", "insert", rs, &[(1, 9, 1, 9)]),
        "fn double(n: i32) -> i32 {\n    let res = n * 2;\n    println!(\"🚀 ~ double ~ res: {:?}\", res);\n    res\n}\n"
    );
}

// ===========================================================================
// Python
// ===========================================================================

#[test]
fn python_insert_in_def_with_docstring_and_return() {
    let src = "\
class UserService:
    async def fetch_user(self, user_id: str):
        \"\"\"Fetch a user by id.
        Returns user dict.
        \"\"\"
        profile = await self.client.get(user_id)
        return profile
";
    // Cursor on param `user_id` -> inserts AFTER the multiline docstring
    assert_eq!(
        run_with("/project/service.py", "python", "insert", src, &[(1, 33, 1, 33)]),
        "\
class UserService:
    async def fetch_user(self, user_id: str):
        \"\"\"Fetch a user by id.
        Returns user dict.
        \"\"\"
        print(\"🚀 ~ fetch_user ~ user_id:\", user_id)
        profile = await self.client.get(user_id)
        return profile
"
    );

    // Cursor on `profile` in assignment
    assert_eq!(
        run_with("/project/service.py", "python", "insert", src, &[(5, 10, 5, 10)]),
        "\
class UserService:
    async def fetch_user(self, user_id: str):
        \"\"\"Fetch a user by id.
        Returns user dict.
        \"\"\"
        profile = await self.client.get(user_id)
        print(\"🚀 ~ fetch_user ~ profile:\", profile)
        return profile
"
    );

    // Cursor on `profile` in `return profile` -> inserts BEFORE return
    assert_eq!(
        run_with("/project/service.py", "python", "insert", src, &[(6, 17, 6, 17)]),
        "\
class UserService:
    async def fetch_user(self, user_id: str):
        \"\"\"Fetch a user by id.
        Returns user dict.
        \"\"\"
        profile = await self.client.get(user_id)
        print(\"🚀 ~ fetch_user ~ profile:\", profile)
        return profile
"
    );
}

#[test]
fn python_control_flow_multiline_and_lambda() {
    let src = "\
def process(items):
    payload = {
        \"count\": len(items),
    }
    match payload:
        case {\"count\": n}:
            if n > 0:
                total = items[0]
";
    // Cursor on `payload` in multiline dict -> inserts after `}`
    assert_eq!(
        run_with("/project/app.py", "python", "insert", src, &[(1, 6, 1, 6)]),
        "\
def process(items):
    payload = {
        \"count\": len(items),
    }
    print(\"🚀 ~ process ~ payload:\", payload)
    match payload:
        case {\"count\": n}:
            if n > 0:
                total = items[0]
"
    );

    // Cursor on `payload` in `match payload:` -> inserts BEFORE match
    assert_eq!(
        run_with("/project/app.py", "python", "insert", src, &[(4, 12, 4, 12)]),
        "\
def process(items):
    payload = {
        \"count\": len(items),
    }
    print(\"🚀 ~ process ~ payload:\", payload)
    match payload:
        case {\"count\": n}:
            if n > 0:
                total = items[0]
"
    );

    // Cursor on `n` in `if n > 0:` -> inserts INSIDE `if` body
    assert_eq!(
        run_with("/project/app.py", "python", "insert", src, &[(6, 15, 6, 15)]),
        "\
def process(items):
    payload = {
        \"count\": len(items),
    }
    match payload:
        case {\"count\": n}:
            if n > 0:
                print(\"🚀 ~ process ~ n:\", n)
                total = items[0]
"
    );

    // Lambda: skip inside lambda param/body, still allow LHS variable and outer arg
    let lam = "fn = lambda x: x + 1\n";
    assert_eq!(run_with("/project/app.py", "python", "insert", lam, &[(0, 12, 0, 12)]), lam);
    assert_eq!(run_with("/project/app.py", "python", "insert", lam, &[(0, 15, 0, 15)]), lam);
    assert_eq!(
        run_with("/project/app.py", "python", "insert", lam, &[(0, 1, 0, 1)]),
        "fn = lambda x: x + 1\nprint(\"🚀 ~ fn:\", fn)\n"
    );

    let map_lam = "res = list(map(lambda x: x + 1, items))\n";
    assert_eq!(
        run_with("/project/app.py", "python", "insert", map_lam, &[(0, 34, 0, 34)]),
        "res = list(map(lambda x: x + 1, items))\nprint(\"🚀 ~ items:\", items)\n"
    );

    // `except ValueError as err:` -> inserts inside except block
    let exc = "\
def parse(raw):
    try:
        return int(raw)
    except ValueError as err:
        return 0
";
    assert_eq!(
        run_with("/project/app.py", "python", "insert", exc, &[(3, 26, 3, 26)]),
        "\
def parse(raw):
    try:
        return int(raw)
    except ValueError as err:
        print(\"🚀 ~ parse ~ err:\", err)
        return 0
"
    );
}

#[test]
fn python_single_line_def_and_batch_commands() {
    let single = "def f(value): return value\n";
    let inserted = run_with("/project/app.py", "python", "insert", single, &[(0, 8, 0, 8)]);
    assert_eq!(inserted, "def f(value): print(\"🚀 ~ f ~ value:\", value); return value\n");
    assert_eq!(
        run_with("/project/app.py", "python", "delete-all", &inserted, &[(0, 0, 0, 0)]),
        single
    );

    let batch_src = "\
def demo():
    doc = \"\"\"
    print(\"🚀 ~ in_docstring:\", a)
    # print(\"🚀 ~ in_docstring_comment:\", a)
    \"\"\"
    a = 1
    print(\"🚀 ~ demo ~ a:\", a)
    # print(\"🚀 ~ demo ~ b:\", b)
    print(\"normal\", a)
";
    let commented = run_with("/project/app.py", "python", "comment-all", batch_src, &[(0, 0, 0, 0)]);
    assert_eq!(
        commented,
        "\
def demo():
    doc = \"\"\"
    print(\"🚀 ~ in_docstring:\", a)
    # print(\"🚀 ~ in_docstring_comment:\", a)
    \"\"\"
    a = 1
    # print(\"🚀 ~ demo ~ a:\", a)
    # print(\"🚀 ~ demo ~ b:\", b)
    print(\"normal\", a)
"
    );

    let uncommented = run_with("/project/app.py", "python", "uncomment-all", &commented, &[(0, 0, 0, 0)]);
    assert_eq!(
        uncommented,
        "\
def demo():
    doc = \"\"\"
    print(\"🚀 ~ in_docstring:\", a)
    # print(\"🚀 ~ in_docstring_comment:\", a)
    \"\"\"
    a = 1
    print(\"🚀 ~ demo ~ a:\", a)
    print(\"🚀 ~ demo ~ b:\", b)
    print(\"normal\", a)
"
    );

    let deleted = run_with("/project/app.py", "python", "delete-all", batch_src, &[(0, 0, 0, 0)]);
    assert_eq!(
        deleted,
        "\
def demo():
    doc = \"\"\"
    print(\"🚀 ~ in_docstring:\", a)
    # print(\"🚀 ~ in_docstring_comment:\", a)
    \"\"\"
    a = 1
    print(\"normal\", a)
"
    );
}

// ===========================================================================
// Java
// ===========================================================================

#[test]
fn java_insert_method_param_return_and_precedence() {
    let src = "\
public class OrderService {
    @Override
    public int calculate(int price, int tax) throws IllegalArgumentException {
        int total = price + tax;
        return total;
    }
}
";
    // Cursor on param `price`
    assert_eq!(
        run_with("/project/OrderService.java", "java", "insert", src, &[(2, 31, 2, 31)]),
        "\
public class OrderService {
    @Override
    public int calculate(int price, int tax) throws IllegalArgumentException {
        System.out.println(\"🚀 ~ calculate ~ price: \" + price);
        int total = price + tax;
        return total;
    }
}
"
    );

    // Selection of binary expression `price + tax` -> wrapped in parens for `+` precedence
    assert_eq!(
        run_with("/project/OrderService.java", "java", "insert", src, &[(3, 20, 3, 31)]),
        "\
public class OrderService {
    @Override
    public int calculate(int price, int tax) throws IllegalArgumentException {
        int total = price + tax;
        System.out.println(\"🚀 ~ calculate ~ price + tax: \" + (price + tax));
        return total;
    }
}
"
    );

    // Cursor on `total` in `return total;` -> inserts BEFORE return
    assert_eq!(
        run_with("/project/OrderService.java", "java", "insert", src, &[(4, 17, 4, 17)]),
        "\
public class OrderService {
    @Override
    public int calculate(int price, int tax) throws IllegalArgumentException {
        int total = price + tax;
        System.out.println(\"🚀 ~ calculate ~ total: \" + total);
        return total;
    }
}
"
    );
}

#[test]
fn java_lambdas_text_blocks_and_batch_commands() {
    let src = "\
class Demo {
    void run(List<String> items) {
        items.forEach(item -> {
            process(item);
        });
        var upper = items.stream().map(x -> x.toUpperCase()).toList();
    }
}
";
    // Block lambda param `item` -> inserts inside `{`
    assert_eq!(
        run_with("/project/Demo.java", "java", "insert", src, &[(2, 24, 2, 24)]),
        "\
class Demo {
    void run(List<String> items) {
        items.forEach(item -> {
            System.out.println(\"🚀 ~ run ~ item: \" + item);
            process(item);
        });
        var upper = items.stream().map(x -> x.toUpperCase()).toList();
    }
}
"
    );

    // Expression lambda `x -> x.toUpperCase()` -> conservatively skipped
    assert_eq!(
        run_with("/project/Demo.java", "java", "insert", src, &[(5, 39, 5, 39)]),
        src
    );
    assert_eq!(
        run_with("/project/Demo.java", "java", "insert", src, &[(5, 45, 5, 45)]),
        src
    );

    // Batch commands ignore Java text blocks `"""..."""` and block comments
    let batch_src = "\
class Demo {
    void run(int a) {
        String sample = \"\"\"
            System.out.println(\"🚀 ~ sample: \" + a);
            \"\"\";
        System.out.println(\"🚀 ~ run ~ a: \" + a);
        System.out.println(\"keep: \" + a);
    }
}
";
    let commented = run_with("/project/Demo.java", "java", "comment-all", batch_src, &[(0, 0, 0, 0)]);
    assert_eq!(
        commented,
        "\
class Demo {
    void run(int a) {
        String sample = \"\"\"
            System.out.println(\"🚀 ~ sample: \" + a);
            \"\"\";
        // System.out.println(\"🚀 ~ run ~ a: \" + a);
        System.out.println(\"keep: \" + a);
    }
}
"
    );
    assert_eq!(
        run_with("/project/Demo.java", "java", "uncomment-all", &commented, &[(0, 0, 0, 0)]),
        batch_src
    );
    assert_eq!(
        run_with("/project/Demo.java", "java", "delete-all", &commented, &[(0, 0, 0, 0)]),
        "\
class Demo {
    void run(int a) {
        String sample = \"\"\"
            System.out.println(\"🚀 ~ sample: \" + a);
            \"\"\";
        System.out.println(\"keep: \" + a);
    }
}
"
    );
}

// ===========================================================================
// Go
// ===========================================================================

#[test]
fn go_auto_imports_fmt_for_no_import_single_import_and_group_import() {
    // 1. No imports yet (only `package main`)
    let no_imp = "\
package main

func main() {
\tcount := 42
}
";
    assert_eq!(
        run_with("/project/main.go", "go", "insert", no_imp, &[(3, 3, 3, 3)]),
        "\
package main

import \"fmt\"

func main() {
\tcount := 42
\tfmt.Println(\"🚀 ~ main ~ count:\", count)
}
"
    );

    // 2. Existing single-line `import "os"` -> adds `import "fmt"` on next line
    let single_imp = "\
package main

import \"os\"

func main() {
\targs := os.Args
}
";
    assert_eq!(
        run_with("/project/main.go", "go", "insert", single_imp, &[(5, 3, 5, 3)]),
        "\
package main

import \"os\"
import \"fmt\"

func main() {
\targs := os.Args
\tfmt.Println(\"🚀 ~ main ~ args:\", args)
}
"
    );

    // 3. Existing grouped `import (...)` -> adds `"fmt"` inside group
    let group_imp = "\
package main

import (
\t\"net/http\"
\t\"os\"
)

func main() {
\targs := os.Args
}
";
    assert_eq!(
        run_with("/project/main.go", "go", "insert", group_imp, &[(8, 3, 8, 3)]),
        "\
package main

import (
\t\"net/http\"
\t\"os\"
\t\"fmt\"
)

func main() {
\targs := os.Args
\tfmt.Println(\"🚀 ~ main ~ args:\", args)
}
"
    );

    // 4. Already imports `"fmt"` -> does NOT add duplicate import
    let already = "\
package main

import (
\t\"fmt\"
\t\"os\"
)

func main() {
\targs := os.Args
}
";
    assert_eq!(
        run_with("/project/main.go", "go", "insert", already, &[(8, 3, 8, 3)]),
        "\
package main

import (
\t\"fmt\"
\t\"os\"
)

func main() {
\targs := os.Args
\tfmt.Println(\"🚀 ~ main ~ args:\", args)
}
"
    );
}

#[test]
fn go_receiver_method_control_flow_single_line_and_batch() {
    let src = "\
package server

import \"fmt\"

func (s *Server) Handle(req Request) error {
\tcfg := Config{
\t\tHost: req.Host,
\t}
\tif cfg.Host != \"\" {
\t\treturn nil
\t}
\treturn errMissing
}
";
    // Receiver method name is `Handle` (not `s` or `Server`), multiline struct literal inserts after `}`
    assert_eq!(
        run_with("/project/server.go", "go", "insert", src, &[(5, 2, 5, 2)]),
        "\
package server

import \"fmt\"

func (s *Server) Handle(req Request) error {
\tcfg := Config{
\t\tHost: req.Host,
\t}
\tfmt.Println(\"🚀 ~ Handle ~ cfg:\", cfg)
\tif cfg.Host != \"\" {
\t\treturn nil
\t}
\treturn errMissing
}
"
    );

    // Cursor on `errMissing` in `return errMissing` -> inserts BEFORE return
    assert_eq!(
        run_with("/project/server.go", "go", "insert", src, &[(11, 10, 11, 10)]),
        "\
package server

import \"fmt\"

func (s *Server) Handle(req Request) error {
\tcfg := Config{
\t\tHost: req.Host,
\t}
\tif cfg.Host != \"\" {
\t\treturn nil
\t}
\tfmt.Println(\"🚀 ~ Handle ~ errMissing:\", errMissing)
\treturn errMissing
}
"
    );

    // Single-line Go function round-trip (inserts `;` separator cleanly!)
    let single = "package p\n\nimport \"fmt\"\n\nfunc id(v int) int { return v }\n";
    let inserted = run_with("/project/p.go", "go", "insert", single, &[(4, 28, 4, 28)]);
    assert_eq!(
        inserted,
        "package p\n\nimport \"fmt\"\n\nfunc id(v int) int { fmt.Println(\"🚀 ~ id ~ v:\", v); return v }\n"
    );
    let commented = run_with("/project/p.go", "go", "comment-all", &inserted, &[(0, 0, 0, 0)]);
    assert_eq!(
        commented,
        "package p\n\nimport \"fmt\"\n\nfunc id(v int) int { /* fmt.Println(\"🚀 ~ id ~ v:\", v); */ return v }\n"
    );
    assert_eq!(
        run_with("/project/p.go", "go", "uncomment-all", &commented, &[(0, 0, 0, 0)]),
        inserted
    );
    assert_eq!(
        run_with("/project/p.go", "go", "delete-all", &commented, &[(0, 0, 0, 0)]),
        single
    );

    // Batch skips raw backtick strings (even with trailing backslash inside raw string!)
    let raw_src = "\
package p

import \"fmt\"

func demo(v int) {
\ts := `\\
fmt.Println(\"🚀 ~ inside_raw:\", v)
`
\tfmt.Println(\"🚀 ~ demo ~ v:\", v)
}
";
    assert_eq!(
        run_with("/project/p.go", "go", "delete-all", raw_src, &[(0, 0, 0, 0)]),
        "\
package p

import \"fmt\"

func demo(v int) {
\ts := `\\
fmt.Println(\"🚀 ~ inside_raw:\", v)
`
}
"
    );
}

// ===========================================================================
// Rust
// ===========================================================================

#[test]
fn rust_insert_lifetimes_where_clause_and_tail_return() {
    let src = "\
pub async fn compute<'a, T>(input: &'a T) -> i32
where
    T: std::fmt::Debug,
{
    let count = input.len();
    count
}
";
    // Cursor on param `input` (header has lifetime `'a` and multiline `where` clause!)
    assert_eq!(
        run_with("/project/lib.rs", "rust", "insert", src, &[(0, 30, 0, 30)]),
        "\
pub async fn compute<'a, T>(input: &'a T) -> i32
where
    T: std::fmt::Debug,
{
    println!(\"🚀 ~ compute ~ input: {:?}\", input);
    let count = input.len();
    count
}
"
    );

    // Cursor on implicit tail return expression `count` -> inserts BEFORE so return type stays i32!
    assert_eq!(
        run_with("/project/lib.rs", "rust", "insert", src, &[(5, 6, 5, 6)]),
        "\
pub async fn compute<'a, T>(input: &'a T) -> i32
where
    T: std::fmt::Debug,
{
    let count = input.len();
    println!(\"🚀 ~ compute ~ count: {:?}\", count);
    count
}
"
    );

    // Single-line function with implicit tail return
    let single = "fn identity(x: i32) -> i32 { x }\n";
    let inserted = run_with("/project/lib.rs", "rust", "insert", single, &[(0, 29, 0, 29)]);
    assert_eq!(
        inserted,
        "fn identity(x: i32) -> i32 { println!(\"🚀 ~ identity ~ x: {:?}\", x); x }\n"
    );
    assert_eq!(
        run_with("/project/lib.rs", "rust", "delete-all", &inserted, &[(0, 0, 0, 0)]),
        single
    );
}

#[test]
fn rust_closures_match_arms_braces_escape_and_nested_comments() {
    let src = "\
fn process(opt: Option<i32>, items: &[i32]) {
    let p = Point { x: 1, y: 2 };
    items.iter().for_each(|item| {
        use_item(item);
    });
    let doubled: Vec<_> = items.iter().map(|n| n * 2).collect();
    match opt {
        Some(val) => {
            use_item(&val);
        }
        None => 0,
    }
}
";
    // Block closure param `item` -> inserts inside `{`
    assert_eq!(
        run_with("/project/lib.rs", "rust", "insert", src, &[(2, 29, 2, 29)]),
        "\
fn process(opt: Option<i32>, items: &[i32]) {
    let p = Point { x: 1, y: 2 };
    items.iter().for_each(|item| {
        println!(\"🚀 ~ process ~ item: {:?}\", item);
        use_item(item);
    });
    let doubled: Vec<_> = items.iter().map(|n| n * 2).collect();
    match opt {
        Some(val) => {
            use_item(&val);
        }
        None => 0,
    }
}
"
    );

    // Expression closure `|n| n * 2` -> conservatively skipped
    assert_eq!(run_with("/project/lib.rs", "rust", "insert", src, &[(5, 45, 5, 45)]), src);
    assert_eq!(run_with("/project/lib.rs", "rust", "insert", src, &[(5, 48, 5, 48)]), src);

    // Match block arm `Some(val) => {` -> inserts inside `{`
    assert_eq!(
        run_with("/project/lib.rs", "rust", "insert", src, &[(7, 14, 7, 14)]),
        "\
fn process(opt: Option<i32>, items: &[i32]) {
    let p = Point { x: 1, y: 2 };
    items.iter().for_each(|item| {
        use_item(item);
    });
    let doubled: Vec<_> = items.iter().map(|n| n * 2).collect();
    match opt {
        Some(val) => {
            println!(\"🚀 ~ process ~ val: {:?}\", val);
            use_item(&val);
        }
        None => 0,
    }
}
"
    );

    // Match expression arm `None => 0,` -> skipped
    assert_eq!(run_with("/project/lib.rs", "rust", "insert", src, &[(10, 10, 10, 10)]), src);

    // Selecting expression with `{` / `}` escapes them as `{{` / `}}` in format string
    assert_eq!(
        run_with("/project/lib.rs", "rust", "insert", src, &[(1, 12, 1, 32)]),
        "\
fn process(opt: Option<i32>, items: &[i32]) {
    let p = Point { x: 1, y: 2 };
    println!(\"🚀 ~ process ~ Point {{ x: 1, y: 2 }}: {:?}\", Point { x: 1, y: 2 });
    items.iter().for_each(|item| {
        use_item(item);
    });
    let doubled: Vec<_> = items.iter().map(|n| n * 2).collect();
    match opt {
        Some(val) => {
            use_item(&val);
        }
        None => 0,
    }
}
"
    );

    // Batch commands respect nested `/* /* */ */` comments and raw strings `r#"..."#`
    let batch_src = "\
fn demo(v: i32) {
    /* outer
    /* inner */
    println!(\"🚀 ~ nested_comment: {:?}\", v);
    */
    let raw = r#\"
    println!(\"🚀 ~ raw_string: {:?}\", v);
    \"#;
    let ch = '\\'';
    println!(\"🚀 ~ demo ~ v: {:?}\", v);
}
";
    let commented = run_with("/project/lib.rs", "rust", "comment-all", batch_src, &[(0, 0, 0, 0)]);
    assert_eq!(
        commented,
        "\
fn demo(v: i32) {
    /* outer
    /* inner */
    println!(\"🚀 ~ nested_comment: {:?}\", v);
    */
    let raw = r#\"
    println!(\"🚀 ~ raw_string: {:?}\", v);
    \"#;
    let ch = '\\'';
    // println!(\"🚀 ~ demo ~ v: {:?}\", v);
}
"
    );
    assert_eq!(
        run_with("/project/lib.rs", "rust", "uncomment-all", &commented, &[(0, 0, 0, 0)]),
        batch_src
    );
    assert_eq!(
        run_with("/project/lib.rs", "rust", "delete-all", &commented, &[(0, 0, 0, 0)]),
        "\
fn demo(v: i32) {
    /* outer
    /* inner */
    println!(\"🚀 ~ nested_comment: {:?}\", v);
    */
    let raw = r#\"
    println!(\"🚀 ~ raw_string: {:?}\", v);
    \"#;
    let ch = '\\'';
}
"
    );
}
