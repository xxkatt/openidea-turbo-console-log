mod common;

use common::run_with;

// ===========================================================================
// Unsupported file types & language detection rules
// ===========================================================================

#[test]
fn unsupported_languages_silently_no_op() {
    let md = "# Heading\nconst x = 1;\nconsole.log(\"🚀 ~ x: \", x);\n";
    for cmd in ["insert", "comment-all", "uncomment-all", "delete-all"] {
        assert_eq!(
            run_with("/project/README.md", "markdown", cmd, md, &[(1, 7, 1, 7)]),
            md
        );
    }

    let json = "{\n  \"name\": \"demo\"\n}\n";
    assert_eq!(
        run_with(
            "/project/package.json",
            "json",
            "insert",
            json,
            &[(1, 4, 1, 8)]
        ),
        json
    );

    let go_mod = "module example.com/demo\n\ngo 1.22\n";
    assert_eq!(
        run_with(
            "/project/go.mod",
            "go-mod",
            "insert",
            go_mod,
            &[(0, 10, 0, 10)]
        ),
        go_mod
    );

    // Unsupported extension + empty language ID -> silently no-op
    let unknown = "const x = 1;\n";
    assert_eq!(
        run_with(
            "/project/notes.unknown",
            "",
            "insert",
            unknown,
            &[(0, 6, 0, 7)]
        ),
        unknown
    );
}

#[test]
fn detects_language_from_id_with_unknown_extension_and_from_extension_when_id_empty() {
    // Unknown extension, valid language ID -> uses language ID
    let py = "def greet(name):\n    return name\n";
    assert_eq!(
        run_with(
            "/project/snippet.txt",
            "python",
            "insert",
            py,
            &[(1, 12, 1, 12)]
        ),
        "def greet(name):\n    print(\"🚀 ~ greet ~ name:\", name)\n    return name\n"
    );

    let rs = "fn double(n: i32) -> i32 {\n    let res = n * 2;\n    res\n}\n";
    assert_eq!(
        run_with(
            "/project/snippet.unknown",
            "rust",
            "insert",
            rs,
            &[(1, 9, 1, 9)]
        ),
        "fn double(n: i32) -> i32 {\n    let res = n * 2;\n    println!(\"🚀 ~ double ~ res: {:?}\", res);\n    res\n}\n"
    );

    // Empty language ID, known extension -> falls back to extension
    assert_eq!(
        run_with("/project/app.py", "", "insert", py, &[(1, 12, 1, 12)]),
        "def greet(name):\n    print(\"🚀 ~ greet ~ name:\", name)\n    return name\n"
    );
    assert_eq!(
        run_with("/project/main.rs", "", "insert", rs, &[(1, 9, 1, 9)]),
        "fn double(n: i32) -> i32 {\n    let res = n * 2;\n    println!(\"🚀 ~ double ~ res: {:?}\", res);\n    res\n}\n"
    );
}

// ===========================================================================
// Multi-line selections (silently skipped across all languages)
// ===========================================================================

#[test]
fn multiline_selections_are_silently_skipped_across_all_languages() {
    let ts = "function f() {\n  const a = 1;\n  const b = 2;\n}\n";
    assert_eq!(
        run_with(
            "/project/a.ts",
            "typescript",
            "insert",
            ts,
            &[(1, 2, 2, 14)]
        ),
        ts
    );

    let py = "def f():\n    a = 1\n    b = 2\n";
    assert_eq!(
        run_with("/project/a.py", "python", "insert", py, &[(1, 4, 2, 9)]),
        py
    );

    let java = "class A {\n    void f() {\n        int a = 1;\n        int b = 2;\n    }\n}\n";
    assert_eq!(
        run_with("/project/A.java", "java", "insert", java, &[(2, 8, 3, 18)]),
        java
    );

    let go = "package p\n\nfunc f() {\n\ta := 1\n\tb := 2\n}\n";
    assert_eq!(
        run_with("/project/a.go", "go", "insert", go, &[(3, 1, 4, 7)]),
        go
    );

    let rs = "fn f() {\n    let a = 1;\n    let b = 2;\n}\n";
    assert_eq!(
        run_with("/project/a.rs", "rust", "insert", rs, &[(1, 4, 2, 14)]),
        rs
    );

    // Single-line selection with trailing newline trims cleanly and still works
    assert_eq!(
        run_with("/project/a.py", "python", "insert", py, &[(1, 4, 2, 0)]),
        "def f():\n    a = 1\n    print(\"🚀 ~ f ~ a = 1:\", a = 1)\n    b = 2\n"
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
        run_with(
            "/project/service.py",
            "python",
            "insert",
            src,
            &[(1, 33, 1, 33)]
        ),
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
        run_with(
            "/project/service.py",
            "python",
            "insert",
            src,
            &[(5, 10, 5, 10)]
        ),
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
        run_with(
            "/project/service.py",
            "python",
            "insert",
            src,
            &[(6, 17, 6, 17)]
        ),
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

    assert_eq!(
        run_with(
            "/project/app.py",
            "python",
            "insert",
            src,
            &[(4, 12, 4, 12)]
        ),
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

    assert_eq!(
        run_with(
            "/project/app.py",
            "python",
            "insert",
            src,
            &[(6, 15, 6, 15)]
        ),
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

    let lam = "fn = lambda x: x + 1\n";
    assert_eq!(
        run_with(
            "/project/app.py",
            "python",
            "insert",
            lam,
            &[(0, 12, 0, 12)]
        ),
        lam
    );
    assert_eq!(
        run_with(
            "/project/app.py",
            "python",
            "insert",
            lam,
            &[(0, 15, 0, 15)]
        ),
        lam
    );
    assert_eq!(
        run_with("/project/app.py", "python", "insert", lam, &[(0, 1, 0, 1)]),
        "fn = lambda x: x + 1\nprint(\"🚀 ~ fn:\", fn)\n"
    );

    let map_lam = "res = list(map(lambda x: x + 1, items))\n";
    assert_eq!(
        run_with(
            "/project/app.py",
            "python",
            "insert",
            map_lam,
            &[(0, 34, 0, 34)]
        ),
        "res = list(map(lambda x: x + 1, items))\nprint(\"🚀 ~ items:\", items)\n"
    );

    let exc = "\
def parse(raw):
    try:
        return int(raw)
    except ValueError as err:
        return 0
";
    assert_eq!(
        run_with(
            "/project/app.py",
            "python",
            "insert",
            exc,
            &[(3, 26, 3, 26)]
        ),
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
    let inserted = run_with(
        "/project/app.py",
        "python",
        "insert",
        single,
        &[(0, 8, 0, 8)],
    );
    assert_eq!(
        inserted,
        "def f(value): print(\"🚀 ~ f ~ value:\", value); return value\n"
    );
    assert_eq!(
        run_with(
            "/project/app.py",
            "python",
            "delete-all",
            &inserted,
            &[(0, 0, 0, 0)]
        ),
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
    let commented = run_with(
        "/project/app.py",
        "python",
        "comment-all",
        batch_src,
        &[(0, 0, 0, 0)],
    );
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

    let uncommented = run_with(
        "/project/app.py",
        "python",
        "uncomment-all",
        &commented,
        &[(0, 0, 0, 0)],
    );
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

    let deleted = run_with(
        "/project/app.py",
        "python",
        "delete-all",
        batch_src,
        &[(0, 0, 0, 0)],
    );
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
    assert_eq!(
        run_with(
            "/project/OrderService.java",
            "java",
            "insert",
            src,
            &[(2, 31, 2, 31)]
        ),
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

    assert_eq!(
        run_with(
            "/project/OrderService.java",
            "java",
            "insert",
            src,
            &[(3, 20, 3, 31)]
        ),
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

    assert_eq!(
        run_with(
            "/project/OrderService.java",
            "java",
            "insert",
            src,
            &[(4, 17, 4, 17)]
        ),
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
    assert_eq!(
        run_with(
            "/project/Demo.java",
            "java",
            "insert",
            src,
            &[(2, 24, 2, 24)]
        ),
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

    assert_eq!(
        run_with(
            "/project/Demo.java",
            "java",
            "insert",
            src,
            &[(5, 39, 5, 39)]
        ),
        src
    );
    assert_eq!(
        run_with(
            "/project/Demo.java",
            "java",
            "insert",
            src,
            &[(5, 45, 5, 45)]
        ),
        src
    );

    let batch_src = "\
class Demo {
    void run(int a) {
        String sample = \"\"\"
            System.out.println(\"🚀 ~ sample: \" + a);
            \"\"\";
        /*
        System.out.println(\"🚀 ~ block_comment: \" + a);
        */
        System.out.println(\"🚀 ~ run ~ a: \" + a);
        System.out.println(\"keep: \" + a);
    }
}
";
    let commented = run_with(
        "/project/Demo.java",
        "java",
        "comment-all",
        batch_src,
        &[(0, 0, 0, 0)],
    );
    assert_eq!(
        commented,
        "\
class Demo {
    void run(int a) {
        String sample = \"\"\"
            System.out.println(\"🚀 ~ sample: \" + a);
            \"\"\";
        /*
        System.out.println(\"🚀 ~ block_comment: \" + a);
        */
        // System.out.println(\"🚀 ~ run ~ a: \" + a);
        System.out.println(\"keep: \" + a);
    }
}
"
    );
    assert_eq!(
        run_with(
            "/project/Demo.java",
            "java",
            "uncomment-all",
            &commented,
            &[(0, 0, 0, 0)]
        ),
        batch_src
    );
    assert_eq!(
        run_with(
            "/project/Demo.java",
            "java",
            "delete-all",
            &commented,
            &[(0, 0, 0, 0)]
        ),
        "\
class Demo {
    void run(int a) {
        String sample = \"\"\"
            System.out.println(\"🚀 ~ sample: \" + a);
            \"\"\";
        /*
        System.out.println(\"🚀 ~ block_comment: \" + a);
        */
        System.out.println(\"keep: \" + a);
    }
}
"
    );
}

// ===========================================================================
// Go (including alias, dot, blank imports & multi-cursor ordering)
// ===========================================================================

#[test]
fn go_auto_imports_fmt_for_no_import_single_import_and_group_import() {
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

    let single_imp = "\
package main

import \"os\"

func main() {
\targs := os.Args
}
";
    assert_eq!(
        run_with(
            "/project/main.go",
            "go",
            "insert",
            single_imp,
            &[(5, 3, 5, 3)]
        ),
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
        run_with(
            "/project/main.go",
            "go",
            "insert",
            group_imp,
            &[(8, 3, 8, 3)]
        ),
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
fn go_handles_aliased_dot_and_blank_fmt_imports_without_duplicates() {
    // 1. Aliased single import `import f "fmt"` -> reuses `f.Println(...)`, no duplicate import, batch works!
    let aliased = "\
package main

import f \"fmt\"

func main() {
\tcount := 42
}
";
    let inserted = run_with("/project/main.go", "go", "insert", aliased, &[(5, 3, 5, 3)]);
    assert_eq!(
        inserted,
        "\
package main

import f \"fmt\"

func main() {
\tcount := 42
\tf.Println(\"🚀 ~ main ~ count:\", count)
}
"
    );
    let commented = run_with(
        "/project/main.go",
        "go",
        "comment-all",
        &inserted,
        &[(0, 0, 0, 0)],
    );
    assert_eq!(
        commented,
        "\
package main

import f \"fmt\"

func main() {
\tcount := 42
\t// f.Println(\"🚀 ~ main ~ count:\", count)
}
"
    );
    assert_eq!(
        run_with(
            "/project/main.go",
            "go",
            "uncomment-all",
            &commented,
            &[(0, 0, 0, 0)]
        ),
        inserted
    );
    assert_eq!(
        run_with(
            "/project/main.go",
            "go",
            "delete-all",
            &commented,
            &[(0, 0, 0, 0)]
        ),
        aliased
    );

    // 2. Aliased inside grouped import `import (\n\tf "fmt"\n\t"os"\n)`
    let aliased_group = "\
package main

import (
\tf \"fmt\"
\t\"os\"
)

func main() {
\targs := os.Args
}
";
    assert_eq!(
        run_with(
            "/project/main.go",
            "go",
            "insert",
            aliased_group,
            &[(8, 3, 8, 3)]
        ),
        "\
package main

import (
\tf \"fmt\"
\t\"os\"
)

func main() {
\targs := os.Args
\tf.Println(\"🚀 ~ main ~ args:\", args)
}
"
    );

    // 3. Dot import `import . "fmt"` -> uses `Println(...)`, no duplicate import, batch works!
    let dot_imp = "\
package main

import . \"fmt\"

func main() {
\tcount := 42
}
";
    let dot_inserted = run_with("/project/main.go", "go", "insert", dot_imp, &[(5, 3, 5, 3)]);
    assert_eq!(
        dot_inserted,
        "\
package main

import . \"fmt\"

func main() {
\tcount := 42
\tPrintln(\"🚀 ~ main ~ count:\", count)
}
"
    );
    assert_eq!(
        run_with(
            "/project/main.go",
            "go",
            "delete-all",
            &dot_inserted,
            &[(0, 0, 0, 0)]
        ),
        dot_imp
    );

    // 4. Blank import `import _ "fmt"` -> upgrades in-place to `import "fmt"` (zero duplicates)
    let blank_single = "\
package main

import _ \"fmt\"

func main() {
\tcount := 42
}
";
    assert_eq!(
        run_with(
            "/project/main.go",
            "go",
            "insert",
            blank_single,
            &[(5, 3, 5, 3)]
        ),
        "\
package main

import \"fmt\"

func main() {
\tcount := 42
\tfmt.Println(\"🚀 ~ main ~ count:\", count)
}
"
    );

    let blank_group = "\
package main

import (
\t_ \"fmt\"
\t\"os\"
)

func main() {
\targs := os.Args
}
";
    assert_eq!(
        run_with(
            "/project/main.go",
            "go",
            "insert",
            blank_group,
            &[(8, 3, 8, 3)]
        ),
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
fn go_multi_cursor_mixed_anchors_with_auto_import() {
    // Cursor 1 on `return res` (BeforeLine(4)) + Cursor 2 on `a := 1` (AfterLine(3))
    // Verifies edits are sorted by document position and auto-import merges cleanly.
    let src = "\
package main

func calc() int {
\ta := 1
\treturn a
}
";
    assert_eq!(
        run_with(
            "/project/main.go",
            "go",
            "insert",
            src,
            &[(4, 8, 4, 8), (3, 1, 3, 1)]
        ),
        "\
package main

import \"fmt\"

func calc() int {
\ta := 1
\tfmt.Println(\"🚀 ~ calc ~ a:\", a)
\tfmt.Println(\"🚀 ~ calc ~ a:\", a)
\treturn a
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

    assert_eq!(
        run_with(
            "/project/server.go",
            "go",
            "insert",
            src,
            &[(11, 10, 11, 10)]
        ),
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

    let single = "package p\n\nimport \"fmt\"\n\nfunc id(v int) int { return v }\n";
    let inserted = run_with("/project/p.go", "go", "insert", single, &[(4, 28, 4, 28)]);
    assert_eq!(
        inserted,
        "package p\n\nimport \"fmt\"\n\nfunc id(v int) int { fmt.Println(\"🚀 ~ id ~ v:\", v); return v }\n"
    );
    let commented = run_with(
        "/project/p.go",
        "go",
        "comment-all",
        &inserted,
        &[(0, 0, 0, 0)],
    );
    assert_eq!(
        commented,
        "package p\n\nimport \"fmt\"\n\nfunc id(v int) int { /* fmt.Println(\"🚀 ~ id ~ v:\", v); */ return v }\n"
    );
    assert_eq!(
        run_with(
            "/project/p.go",
            "go",
            "uncomment-all",
            &commented,
            &[(0, 0, 0, 0)]
        ),
        inserted
    );
    assert_eq!(
        run_with(
            "/project/p.go",
            "go",
            "delete-all",
            &commented,
            &[(0, 0, 0, 0)]
        ),
        single
    );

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
        run_with(
            "/project/p.go",
            "go",
            "delete-all",
            raw_src,
            &[(0, 0, 0, 0)]
        ),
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
// Rust (borrowing non-Copy / generics / compound exprs, lifetimes, tail return)
// ===========================================================================

#[test]
fn rust_insert_non_copy_generics_and_compound_expressions() {
    let src = "\
pub async fn compute<'a, T: std::fmt::Debug>(input: &'a T, name: String) -> String
where
    T: Clone,
{
    let items = vec![1, 2, 3];
    let sum = items[0] + items[1];
    let borrowed = &name;
    name
}
";
    // Generic parameter `input` (header has lifetime `'a` and multiline `where` clause)
    assert_eq!(
        run_with("/project/lib.rs", "rust", "insert", src, &[(0, 47, 0, 47)]),
        "\
pub async fn compute<'a, T: std::fmt::Debug>(input: &'a T, name: String) -> String
where
    T: Clone,
{
    println!(\"🚀 ~ compute ~ input: {:?}\", input);
    let items = vec![1, 2, 3];
    let sum = items[0] + items[1];
    let borrowed = &name;
    name
}
"
    );

    // Non-Copy `Vec<i32>` (`println!` implicitly borrows via `format_args!`, never moves ownership)
    assert_eq!(
        run_with("/project/lib.rs", "rust", "insert", src, &[(4, 10, 4, 10)]),
        "\
pub async fn compute<'a, T: std::fmt::Debug>(input: &'a T, name: String) -> String
where
    T: Clone,
{
    let items = vec![1, 2, 3];
    println!(\"🚀 ~ compute ~ items: {:?}\", items);
    let sum = items[0] + items[1];
    let borrowed = &name;
    name
}
"
    );

    // Compound expression selection `items[0] + items[1]`
    assert_eq!(
        run_with("/project/lib.rs", "rust", "insert", src, &[(5, 14, 5, 33)]),
        "\
pub async fn compute<'a, T: std::fmt::Debug>(input: &'a T, name: String) -> String
where
    T: Clone,
{
    let items = vec![1, 2, 3];
    let sum = items[0] + items[1];
    println!(\"🚀 ~ compute ~ items[0] + items[1]: {:?}\", items[0] + items[1]);
    let borrowed = &name;
    name
}
"
    );

    // Borrowed selection `&name`
    assert_eq!(
        run_with("/project/lib.rs", "rust", "insert", src, &[(6, 19, 6, 24)]),
        "\
pub async fn compute<'a, T: std::fmt::Debug>(input: &'a T, name: String) -> String
where
    T: Clone,
{
    let items = vec![1, 2, 3];
    let sum = items[0] + items[1];
    let borrowed = &name;
    println!(\"🚀 ~ compute ~ &name: {:?}\", &name);
    name
}
"
    );

    // Implicit tail return of non-Copy `String` -> inserts BEFORE `name`, preserving ownership & return value
    assert_eq!(
        run_with("/project/lib.rs", "rust", "insert", src, &[(7, 6, 7, 6)]),
        "\
pub async fn compute<'a, T: std::fmt::Debug>(input: &'a T, name: String) -> String
where
    T: Clone,
{
    let items = vec![1, 2, 3];
    let sum = items[0] + items[1];
    let borrowed = &name;
    println!(\"🚀 ~ compute ~ name: {:?}\", name);
    name
}
"
    );

    // Single-line function with implicit tail return
    let single = "fn identity(x: i32) -> i32 { x }\n";
    let inserted = run_with(
        "/project/lib.rs",
        "rust",
        "insert",
        single,
        &[(0, 29, 0, 29)],
    );
    assert_eq!(
        inserted,
        "fn identity(x: i32) -> i32 { println!(\"🚀 ~ identity ~ x: {:?}\", x); x }\n"
    );
    assert_eq!(
        run_with(
            "/project/lib.rs",
            "rust",
            "delete-all",
            &inserted,
            &[(0, 0, 0, 0)]
        ),
        single
    );
}

#[test]
fn rust_println_format_args_preserves_ownership_without_redundant_borrow() {
    // Proves `format!`/`println!` implicitly borrows non-Copy (`String`, `Vec<T>`) and generic `T: Debug`
    // values without moving them and without triggering `clippy::useless_borrows_in_formatting`.
    fn log_generic<T: std::fmt::Debug>(input: T) -> T {
        let _ = format!("🚀 ~ log_generic ~ input: {:?}", input);
        input
    }

    let name = String::from("hello");
    let items = vec![1, 2, 3];
    let _ = format!("🚀 ~ name: {:?}", name);
    let _ = format!("🚀 ~ items: {:?}", items);
    let _ = format!("🚀 ~ sum: {:?}", items[0] + items[1]);
    let moved_after = log_generic(name);
    assert_eq!(moved_after, "hello");
    assert_eq!(items.len(), 3);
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

    assert_eq!(
        run_with("/project/lib.rs", "rust", "insert", src, &[(5, 45, 5, 45)]),
        src
    );
    assert_eq!(
        run_with("/project/lib.rs", "rust", "insert", src, &[(5, 48, 5, 48)]),
        src
    );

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

    assert_eq!(
        run_with(
            "/project/lib.rs",
            "rust",
            "insert",
            src,
            &[(10, 10, 10, 10)]
        ),
        src
    );

    // Selecting struct literal with `{` / `}` escapes them as `{{` / `}}`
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
    let commented = run_with(
        "/project/lib.rs",
        "rust",
        "comment-all",
        batch_src,
        &[(0, 0, 0, 0)],
    );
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
        run_with(
            "/project/lib.rs",
            "rust",
            "uncomment-all",
            &commented,
            &[(0, 0, 0, 0)]
        ),
        batch_src
    );
    assert_eq!(
        run_with(
            "/project/lib.rs",
            "rust",
            "delete-all",
            &commented,
            &[(0, 0, 0, 0)]
        ),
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

// ===========================================================================
// Cross-language edge cases: CRLF, UTF-16 / Chinese identifiers, multi-inline logs
// ===========================================================================

#[test]
fn crlf_is_preserved_across_python_java_go_and_rust() {
    // Python CRLF
    let py = "def calc():\r\n    x = 1\r\n    return x\r\n";
    let py_ins = run_with("/project/a.py", "python", "insert", py, &[(1, 4, 1, 4)]);
    assert_eq!(
        py_ins,
        "def calc():\r\n    x = 1\r\n    print(\"🚀 ~ calc ~ x:\", x)\r\n    return x\r\n"
    );
    assert_eq!(
        run_with(
            "/project/a.py",
            "python",
            "delete-all",
            &py_ins,
            &[(0, 0, 0, 0)]
        ),
        py
    );

    // Java CRLF
    let java = "class A {\r\n    void run() {\r\n        int x = 1;\r\n    }\r\n}\r\n";
    let java_ins = run_with("/project/A.java", "java", "insert", java, &[(2, 12, 2, 12)]);
    assert_eq!(
        java_ins,
        "class A {\r\n    void run() {\r\n        int x = 1;\r\n        System.out.println(\"🚀 ~ run ~ x: \" + x);\r\n    }\r\n}\r\n"
    );
    assert_eq!(
        run_with(
            "/project/A.java",
            "java",
            "delete-all",
            &java_ins,
            &[(0, 0, 0, 0)]
        ),
        java
    );

    // Go CRLF (with auto-import)
    let go = "package main\r\n\r\nfunc main() {\r\n\tx := 1\r\n}\r\n";
    let go_ins = run_with("/project/a.go", "go", "insert", go, &[(3, 1, 3, 1)]);
    assert_eq!(
        go_ins,
        "package main\r\n\r\nimport \"fmt\"\r\n\r\nfunc main() {\r\n\tx := 1\r\n\tfmt.Println(\"🚀 ~ main ~ x:\", x)\r\n}\r\n"
    );
    assert_eq!(
        run_with(
            "/project/a.go",
            "go",
            "delete-all",
            &go_ins,
            &[(0, 0, 0, 0)]
        ),
        "package main\r\n\r\nimport \"fmt\"\r\n\r\nfunc main() {\r\n\tx := 1\r\n}\r\n"
    );

    // Rust CRLF
    let rs = "fn run() {\r\n    let x = 1;\r\n}\r\n";
    let rs_ins = run_with("/project/a.rs", "rust", "insert", rs, &[(1, 8, 1, 8)]);
    assert_eq!(
        rs_ins,
        "fn run() {\r\n    let x = 1;\r\n    println!(\"🚀 ~ run ~ x: {:?}\", x);\r\n}\r\n"
    );
    assert_eq!(
        run_with(
            "/project/a.rs",
            "rust",
            "delete-all",
            &rs_ins,
            &[(0, 0, 0, 0)]
        ),
        rs
    );
}

#[test]
fn utf16_surrogate_pairs_and_chinese_identifiers_work_across_languages() {
    // Emoji `🚀` is 2 UTF-16 code units; Chinese char is 1 UTF-16 code unit (3 UTF-8 bytes).
    // Python: `    标签 = "🚀"; 数量 = 1` -> cursor on `数量` at UTF-16 col 16
    let py = "def 统计():\n    标签 = \"🚀\"\n    数量 = 1\n";
    assert_eq!(
        run_with("/project/u.py", "python", "insert", py, &[(2, 5, 2, 5)]),
        "def 统计():\n    标签 = \"🚀\"\n    数量 = 1\n    print(\"🚀 ~ 统计 ~ 数量:\", 数量)\n"
    );

    // Java: cursor after emoji literal on the same line (UTF-16 col offset verification)
    // Line 1: `        String tag = "🚀"; int 数量 = 1;`
    // UTF-16 offsets: `        String tag = "` (22) + `🚀` (2) + `"; int ` (7) = 31 -> `数` is at 31
    let java =
        "class U {\n    void 统计() {\n        String tag = \"🚀\"; int 数量 = 1;\n    }\n}\n";
    assert_eq!(
        run_with("/project/U.java", "java", "insert", java, &[(2, 32, 2, 32)]),
        "class U {\n    void 统计() {\n        String tag = \"🚀\"; int 数量 = 1;\n        System.out.println(\"🚀 ~ 统计 ~ 数量: \" + 数量);\n    }\n}\n"
    );

    // Go: Chinese identifier & emoji string on same line
    let go = "package p\n\nimport \"fmt\"\n\nfunc 统计() {\n\t_ = \"🚀\"; 数量 := 1\n}\n";
    // `\t_ = "` (6) + `🚀` (2) + `"; ` (3) = 11 -> `数` at 11, `量` at 12
    assert_eq!(
        run_with("/project/u.go", "go", "insert", go, &[(5, 12, 5, 12)]),
        "package p\n\nimport \"fmt\"\n\nfunc 统计() {\n\t_ = \"🚀\"; 数量 := 1\n\tfmt.Println(\"🚀 ~ 统计 ~ 数量:\", 数量)\n}\n"
    );

    // Rust: Chinese identifier & emoji string on same line
    let rs = "fn 统计() {\n    let _ = \"🚀\"; let 数量 = 1;\n}\n";
    // `    let _ = "` (13) + `🚀` (2) + `"; let ` (7) = 22 -> `数` at 22
    assert_eq!(
        run_with("/project/u.rs", "rust", "insert", rs, &[(1, 23, 1, 23)]),
        "fn 统计() {\n    let _ = \"🚀\"; let 数量 = 1;\n    println!(\"🚀 ~ 统计 ~ 数量: {:?}\", 数量);\n}\n"
    );
}

#[test]
fn multiple_inline_logs_on_same_line_round_trip_batch_operations() {
    // Rust single-line block with TWO turbo logs on the same line
    let rs = "fn f(a: i32, b: i32) -> i32 { println!(\"🚀 ~ f ~ a: {:?}\", a); println!(\"🚀 ~ f ~ b: {:?}\", b); a + b }\n";
    let rs_commented = run_with("/project/a.rs", "rust", "comment-all", rs, &[(0, 0, 0, 0)]);
    assert_eq!(
        rs_commented,
        "fn f(a: i32, b: i32) -> i32 { /* println!(\"🚀 ~ f ~ a: {:?}\", a); */ /* println!(\"🚀 ~ f ~ b: {:?}\", b); */ a + b }\n"
    );
    assert_eq!(
        run_with(
            "/project/a.rs",
            "rust",
            "uncomment-all",
            &rs_commented,
            &[(0, 0, 0, 0)]
        ),
        rs
    );
    assert_eq!(
        run_with(
            "/project/a.rs",
            "rust",
            "delete-all",
            &rs_commented,
            &[(0, 0, 0, 0)]
        ),
        "fn f(a: i32, b: i32) -> i32 { a + b }\n"
    );
    assert_eq!(
        run_with("/project/a.rs", "rust", "delete-all", rs, &[(0, 0, 0, 0)]),
        "fn f(a: i32, b: i32) -> i32 { a + b }\n"
    );

    // Java single-line block with TWO turbo logs
    let java = "class A { int f(int a, int b) { System.out.println(\"🚀 ~ f ~ a: \" + a); System.out.println(\"🚀 ~ f ~ b: \" + b); return a + b; } }\n";
    let java_commented = run_with(
        "/project/A.java",
        "java",
        "comment-all",
        java,
        &[(0, 0, 0, 0)],
    );
    assert_eq!(
        java_commented,
        "class A { int f(int a, int b) { /* System.out.println(\"🚀 ~ f ~ a: \" + a); */ /* System.out.println(\"🚀 ~ f ~ b: \" + b); */ return a + b; } }\n"
    );
    assert_eq!(
        run_with(
            "/project/A.java",
            "java",
            "uncomment-all",
            &java_commented,
            &[(0, 0, 0, 0)]
        ),
        java
    );
    assert_eq!(
        run_with(
            "/project/A.java",
            "java",
            "delete-all",
            &java_commented,
            &[(0, 0, 0, 0)]
        ),
        "class A { int f(int a, int b) { return a + b; } }\n"
    );

    // Go single-line block with TWO turbo logs
    let go = "package p\n\nimport \"fmt\"\n\nfunc f(a, b int) int { fmt.Println(\"🚀 ~ f ~ a:\", a); fmt.Println(\"🚀 ~ f ~ b:\", b); return a + b }\n";
    let go_commented = run_with("/project/a.go", "go", "comment-all", go, &[(0, 0, 0, 0)]);
    assert_eq!(
        go_commented,
        "package p\n\nimport \"fmt\"\n\nfunc f(a, b int) int { /* fmt.Println(\"🚀 ~ f ~ a:\", a); */ /* fmt.Println(\"🚀 ~ f ~ b:\", b); */ return a + b }\n"
    );
    assert_eq!(
        run_with(
            "/project/a.go",
            "go",
            "uncomment-all",
            &go_commented,
            &[(0, 0, 0, 0)]
        ),
        go
    );
    assert_eq!(
        run_with(
            "/project/a.go",
            "go",
            "delete-all",
            &go_commented,
            &[(0, 0, 0, 0)]
        ),
        "package p\n\nimport \"fmt\"\n\nfunc f(a, b int) int { return a + b }\n"
    );

    // Python single-line suite with TWO turbo logs -> delete-all removes both cleanly
    let py = "def f(a, b): print(\"🚀 ~ f ~ a:\", a); print(\"🚀 ~ f ~ b:\", b); return a + b\n";
    assert_eq!(
        run_with("/project/a.py", "python", "delete-all", py, &[(0, 0, 0, 0)]),
        "def f(a, b): return a + b\n"
    );
}
