use indoc::indoc;

use crate::{Code, test_support::Analyzed};

const WEB: &str = indoc! {r#"
    #[scope::rule(.Import)]
    #[meta::targets([.Module])]
    pub attribute uses(_ module: ModuleRef, #[refs::within(module)] members: Vec<CallableRef>);

    #[scope::rule(.Import)]
    #[meta::targets([.Module])]
    pub attribute uses(_ module: ModuleRef, #[refs::within(module)] types: Vec<TypeRef>);

    #[meta::targets([.Module])]
    pub attribute plain(_ module: ModuleRef, #[refs::within(module)] members: Vec<CallableRef>);

    #[meta::targets([.Function])]
    pub attribute column();
"#};

const HANDLERS: &str = indoc! {r#"
    pub struct Json {
        pub body: String,
    }

    pub function not_found() -> Int { 404 }

    function hidden() -> Int { 0 }
"#};

fn package(main: &str) -> Analyzed {
    Analyzed::package(
        &[
            ("/app/package.nv", "#![project::package(app)]"),
            ("/app/src/main.nv", main),
            ("/app/src/web.nv", WEB),
            ("/app/src/handlers.nv", HANDLERS),
        ],
        "/app",
    )
}

fn codes(analyzed: &Analyzed) -> Vec<Code> {
    let file = analyzed.file("src/main.nv");
    analyzed
        .analysis()
        .diagnostics(file)
        .iter()
        .map(|diagnostic| Code::of(diagnostic).expect("a declared diagnostic code"))
        .collect()
}

#[test]
fn a_package_attribute_binds_names_like_scope_import() {
    let main = indoc! {r#"
        #![scope::import(web, members: [uses])]
        #![uses(handlers, members: [not_found])]
        #![web::uses(handlers, types: [Json])]

        function run() -> Int {
            let reply = Json(body: "missing");
            not_found()
        }
    "#};
    let analyzed = package(main);
    assert_eq!(codes(&analyzed), Vec::<Code>::new());
    let file = analyzed.file("src/main.nv");
    let offset = main.find("uses(handlers").unwrap();
    let (target, declaration) = analyzed.analysis().symbol_at(file, offset).unwrap();
    assert_eq!(target, analyzed.file("src/web.nv"));
    assert!(declaration.signature.contains("members: Vec<CallableRef>"));
}

#[test]
fn only_a_declared_scope_rule_binds_names() {
    let analyzed = package(indoc! {r#"
        #![scope::import(web, members: [plain])]
        #![plain(handlers, members: [not_found])]

        function run() -> Int { not_found() }
    "#});
    assert_eq!(codes(&analyzed), vec![Code::UnknownFunction]);
}

#[test]
fn a_package_import_checks_member_visibility() {
    let analyzed = package(indoc! {r#"
        #![web::uses(handlers, members: [hidden])]

        function run() -> Int { 1 }
    "#});
    assert_eq!(codes(&analyzed), vec![Code::PrivateMember]);
}

#[test]
fn struct_fields_are_private_outside_their_file() {
    let analyzed = Analyzed::package(
        &[
            ("/app/package.nv", ""),
            (
                "/app/src/cell.nv",
                indoc! {r#"
                    pub struct Cell {
                        pub value: Int,
                        sealed: Int = 0,
                    }
                "#},
            ),
            (
                "/app/src/main.nv",
                indoc! {r#"
                    #![scope::import(cell, types: [Cell])]

                    function leak(_ cell: Cell) -> Int {
                        cell.sealed
                    }
                "#},
            ),
        ],
        "/app",
    );
    assert_eq!(codes(&analyzed), vec![Code::PrivateMember]);
}

#[test]
fn a_package_scope_rule_needs_a_module_and_a_selector() {
    let analyzed = Analyzed::package(
        &[
            ("/app/package.nv", "#![project::package(app)]"),
            (
                "/app/src/main.nv",
                indoc! {r#"
                    #[scope::rule(.Import)]
                    #[meta::targets([.Module])]
                    pub attribute named(_ name: String, members: Vec<CallableRef>);
                "#},
            ),
        ],
        "/app",
    );
    assert_eq!(codes(&analyzed), vec![Code::AttributeDeclaration]);
}

#[test]
fn attribute_completion_offers_each_declaration_once() {
    let main = indoc! {r#"
        #![scope::import(web, members: [column])]

        #[
        function run() -> Int { 1 }
    "#};
    let analyzed = package(main);
    let file = analyzed.file("src/main.nv");
    let offset = main.find("#[\n").unwrap() + 2;
    let completions = analyzed
        .analysis()
        .completions(&analyzed.sources(), file, offset);
    let names: Vec<_> = completions.iter().map(|item| item.name.as_ref()).collect();
    let columns: Vec<_> = names
        .iter()
        .filter(|name| name.ends_with("column"))
        .collect();
    assert_eq!(columns, [&"column"], "{names:?}");
    let docs: Vec<_> = names
        .iter()
        .filter(|name| name.ends_with("::doc"))
        .collect();
    assert_eq!(docs, [&"meta::doc"], "{names:?}");
    let mut unique = names.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), names.len(), "{names:?}");

    let qualified = main.replacen("#[\n", "#[web::col\n", 1);
    let analyzed = package(&qualified);
    let file = analyzed.file("src/main.nv");
    let offset = qualified.find("#[web::col").unwrap() + "#[web::col".len();
    let completions = analyzed
        .analysis()
        .completions(&analyzed.sources(), file, offset);
    let names: Vec<_> = completions.iter().map(|item| item.name.as_ref()).collect();
    assert_eq!(names, ["web::column"]);
}
