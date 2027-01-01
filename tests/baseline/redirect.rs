// The preflight and timed loops share the same engines and requests.
use adblock::{Engine, FilterSet, request::Request, resources::Resource};
use base64::{engine::Engine as _, prelude::BASE64_STANDARD};

const SOURCE: &str = "https://publisher.test/";
const SCRIPT: &str =
    "data:application/javascript;base64,KGZ1bmN0aW9uKCkgewogICAgJ3VzZSBzdHJpY3QnOwp9KSgpOwo=";
const TEXT: &str = "data:text/plain;base64,Cg==";

#[derive(Clone)]
struct Case {
    name: &'static str,
    request: Request,
    block: bool,
    redirect: Option<&'static str>,
}

pub struct Workload {
    pub spelling: &'static str,
    pub engine: Engine,
    cases: Vec<Case>,
}

fn resources() -> Vec<Resource> {
    use adblock::resources::{MimeType, PermissionMask, ResourceType};

    #[cfg(feature = "resource-assembler")]
    let mut resources = {
        use std::path::Path;
        adblock::resources::resource_assembler::assemble_web_accessible_resources(
            Path::new("data/test/fake-uBO-files/web_accessible_resources"),
            Path::new("data/test/fake-uBO-files/redirect-resources.js"),
        )
    };
    #[cfg(not(feature = "resource-assembler"))]
    let mut resources: Vec<_> = [("noop.js", "noopjs"), ("noop.txt", "nooptext")]
        .into_iter()
        .map(|(name, alias)| {
            let path = format!("data/test/fake-uBO-files/web_accessible_resources/{name}");
            Resource {
                name: name.into(),
                aliases: vec![alias.into()],
                kind: ResourceType::Mime(MimeType::from_extension(name)),
                content: BASE64_STANDARD.encode(std::fs::read(path).unwrap()),
                dependencies: vec![],
                permission: Default::default(),
            }
        })
        .collect();
    resources.push(Resource {
        name: "private.js".into(),
        aliases: vec![],
        kind: ResourceType::Mime(MimeType::ApplicationJavascript),
        content: BASE64_STANDARD.encode("private"),
        dependencies: vec![],
        permission: PermissionMask::from_bits(1),
    });
    resources
}

pub fn workloads(background: &str) -> [Workload; 2] {
    ["domain", "from"].map(|spelling| {
        let mut set = FilterSet::new(false);
        if !background.is_empty() {
            set.add_filter_list(background.into(), Default::default());
        }
        let mut rules = String::new();
        for (path, target) in [
            ("file", "noopjs"),
            ("second", "noop.txt"),
            ("private", "private.js"),
            ("file", "noopjs"),
        ] {
            rules.push_str(&format!(
                "||cdn.test/{path}.js|$script,redirect={target},{spelling}=publisher.test\n"
            ));
        }
        set.add_filter_list(rules, Default::default());
        let mut engine = Engine::new_with_filter_set(set);
        engine.use_resources(resources());
        let cases = [
            ("hit", "cdn.test/file.js", SOURCE, true, Some(SCRIPT)),
            ("second", "cdn.test/second.js", SOURCE, true, Some(TEXT)),
            ("host", "other.test/file.js", SOURCE, false, None),
            ("path", "cdn.test/other.js", SOURCE, false, None),
            (
                "source",
                "cdn.test/file.js",
                "https://unrelated.test/",
                false,
                None,
            ),
            ("restricted", "cdn.test/private.js", SOURCE, true, None),
        ]
        .into_iter()
        .map(|(name, url, source, block, redirect)| Case {
            name,
            request: Request::new(&format!("https://{url}"), source, "script", "get").unwrap(),
            block,
            redirect,
        })
        .collect();
        Workload {
            spelling,
            engine,
            cases,
        }
    })
}

pub fn verify(groups: &[Workload]) {
    assert_eq!(
        groups.iter().map(|g| g.spelling).collect::<Vec<_>>(),
        ["domain", "from"]
    );
    for group in groups {
        let mut hits = 0;
        let mut misses = 0;
        let ids: Vec<_> = group.cases.iter().map(|case| case.name).collect();
        assert_eq!(
            ids,
            ["hit", "second", "host", "path", "source", "restricted"]
        );
        for case in &group.cases {
            let result = group.engine.check_network_request(&case.request);
            assert_eq!(
                result.should_block(),
                case.block,
                "{} {}",
                group.spelling,
                case.name
            );
            assert_eq!(
                result.redirect.as_deref(),
                case.redirect,
                "{} {}",
                group.spelling,
                case.name
            );
            hits += usize::from(result.redirect.is_some());
            misses += usize::from(!result.should_block());
        }
        assert_eq!((hits, misses), (2, 3));
        eprintln!(
            "redirect {} assembler={} hits={hits} misses={misses} restricted=1",
            group.spelling,
            cfg!(feature = "resource-assembler")
        );
    }
}

impl Workload {
    pub fn requests(&self) -> impl ExactSizeIterator<Item = &Request> {
        self.cases.iter().map(|case| &case.request)
    }
}
