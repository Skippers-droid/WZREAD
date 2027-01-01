use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use wzsource::compat::{
    CompatEngine, DexEngine, DexFile, HttpRequest, HttpResponse, HttpTransport, Package,
    PackageKind, ReqwestHost, Value,
};
use wzsource::runtime::compat::CompatRuntime;
use wzsource::runtime::{SourceId, SourceRuntime};

#[derive(Clone)]
struct ProtoSpec {
    shorty_idx: u32,
    return_type_idx: u16,
    parameters: Vec<u16>,
}

#[derive(Clone)]
struct MethodSpec {
    class_idx: u16,
    proto_idx: u16,
    name_idx: u32,
}

struct DexBuilder {
    strings: Vec<String>,
    types: Vec<String>,
    protos: Vec<ProtoSpec>,
    methods: Vec<MethodSpec>,
    insns: Vec<u16>,
    extra_methods: Vec<(usize, Vec<u16>, u16)>,
    registers_size: u16,
    ins_size: u16,
    access_flags: u32,
}

impl DexBuilder {
    fn new(return_type: &str, insns: Vec<u16>) -> Self {
        let mut builder = Self {
            strings: Vec::new(),
            types: Vec::new(),
            protos: Vec::new(),
            methods: Vec::new(),
            insns,
            extra_methods: Vec::new(),
            registers_size: 4,
            ins_size: 0,
            access_flags: 0x0009,
        };
        builder.intern_type("LTest;");
        builder.intern_type("Ljava/lang/Object;");
        builder.intern_string("Test.java");
        let descriptor = format!("(){}", return_type);
        builder.add_method("LTest;", "run", &descriptor);
        builder
    }

    fn intern_string(&mut self, value: &str) -> u32 {
        if let Some(index) = self.strings.iter().position(|item| item == value) {
            return index as u32;
        }
        self.strings.push(value.to_string());
        (self.strings.len() - 1) as u32
    }

    fn intern_type(&mut self, value: &str) -> u16 {
        self.intern_string(value);
        if let Some(index) = self.types.iter().position(|item| item == value) {
            return index as u16;
        }
        self.types.push(value.to_string());
        (self.types.len() - 1) as u16
    }

    fn intern_proto(&mut self, parameters: &[String], return_type: &str) -> u16 {
        let return_type_idx = self.intern_type(return_type);
        let parameter_types = parameters
            .iter()
            .map(|parameter| self.intern_type(parameter))
            .collect::<Vec<_>>();
        if let Some(index) = self.protos.iter().position(|proto| {
            proto.return_type_idx == return_type_idx && proto.parameters == parameter_types
        }) {
            return index as u16;
        }
        let shorty = shorty(parameters, return_type);
        let shorty_idx = self.intern_string(&shorty);
        self.protos.push(ProtoSpec {
            shorty_idx,
            return_type_idx,
            parameters: parameter_types,
        });
        (self.protos.len() - 1) as u16
    }

    fn add_method(&mut self, class_name: &str, name: &str, descriptor: &str) -> usize {
        let (parameters, return_type) = parse_descriptor(descriptor);
        let class_idx = self.intern_type(class_name);
        let proto_idx = self.intern_proto(&parameters, &return_type);
        let name_idx = self.intern_string(name);
        self.methods.push(MethodSpec {
            class_idx,
            proto_idx,
            name_idx,
        });
        self.methods.len() - 1
    }

    fn add_code_method(
        &mut self,
        name: &str,
        descriptor: &str,
        insns: Vec<u16>,
        ins_size: u16,
    ) -> usize {
        let index = self.add_method("LTest;", name, descriptor);
        self.extra_methods.push((index, insns, ins_size));
        index
    }

    fn build(self) -> Vec<u8> {
        let string_ids_off = 0x70usize;
        let type_ids_off = string_ids_off + self.strings.len() * 4;
        let proto_ids_off = type_ids_off + self.types.len() * 4;
        let method_ids_off = proto_ids_off + self.protos.len() * 12;
        let class_defs_off = method_ids_off + self.methods.len() * 8;
        let data_off = align4(class_defs_off + 32);
        let mut data = Vec::new();
        let mut string_offsets = Vec::with_capacity(self.strings.len());
        for value in &self.strings {
            string_offsets.push(data_off + data.len());
            let mut block = Vec::new();
            push_uleb(&mut block, value.encode_utf16().count() as u32);
            block.extend_from_slice(value.as_bytes());
            block.push(0);
            data.extend_from_slice(&block);
        }
        let mut proto_offsets = vec![0u32; self.protos.len()];
        for (index, proto) in self.protos.iter().enumerate() {
            if proto.parameters.is_empty() {
                continue;
            }
            while (data_off + data.len()) % 4 != 0 {
                data.push(0);
            }
            proto_offsets[index] = (data_off + data.len()) as u32;
            push_u32(&mut data, proto.parameters.len() as u32);
            for parameter in &proto.parameters {
                push_u16(&mut data, *parameter);
            }
        }
        while (data_off + data.len()) % 4 != 0 {
            data.push(0);
        }
        let mut code_methods = vec![0usize];
        code_methods.extend(self.extra_methods.iter().map(|(index, _, _)| *index));
        code_methods.sort_unstable();
        code_methods.dedup();
        let mut code_offsets = vec![0u32; self.methods.len()];
        for index in code_methods.iter().copied() {
            let (insns, ins_size) = if index == 0 {
                (self.insns.clone(), self.ins_size)
            } else {
                self.extra_methods
                    .iter()
                    .find(|(method, _, _)| *method == index)
                    .map(|(_, insns, ins_size)| (insns.clone(), *ins_size))
                    .unwrap_or_default()
            };
            while (data_off + data.len()) % 4 != 0 {
                data.push(0);
            }
            code_offsets[index] = (data_off + data.len()) as u32;
            let mut code = Vec::new();
            push_u16(&mut code, self.registers_size);
            push_u16(&mut code, ins_size);
            push_u16(&mut code, 5);
            push_u16(&mut code, 0);
            push_u32(&mut code, 0);
            push_u32(&mut code, insns.len() as u32);
            for unit in insns {
                push_u16(&mut code, unit);
            }
            data.extend_from_slice(&code);
        }
        let class_data_off = data_off + data.len();
        let mut class_data = Vec::new();
        push_uleb(&mut class_data, 0);
        push_uleb(&mut class_data, 0);
        push_uleb(&mut class_data, code_methods.len() as u32);
        push_uleb(&mut class_data, 0);
        let mut previous = 0u32;
        for index in code_methods {
            push_uleb(&mut class_data, index as u32 - previous);
            push_uleb(&mut class_data, self.access_flags);
            push_uleb(&mut class_data, code_offsets[index]);
            previous = index as u32;
        }
        data.extend_from_slice(&class_data);

        let mut bytes = vec![0u8; data_off];
        bytes.extend_from_slice(&data);
        for (index, offset) in string_offsets.iter().enumerate() {
            put_u32(&mut bytes, string_ids_off + index * 4, *offset as u32);
        }
        for (index, descriptor) in self.types.iter().enumerate() {
            let string_index = self
                .strings
                .iter()
                .position(|value| value == descriptor)
                .unwrap() as u32;
            put_u32(&mut bytes, type_ids_off + index * 4, string_index);
        }
        for (index, proto) in self.protos.iter().enumerate() {
            let offset = proto_ids_off + index * 12;
            put_u32(&mut bytes, offset, proto.shorty_idx);
            put_u32(&mut bytes, offset + 4, u32::from(proto.return_type_idx));
            put_u32(&mut bytes, offset + 8, proto_offsets[index]);
        }
        for (index, method) in self.methods.iter().enumerate() {
            let offset = method_ids_off + index * 8;
            put_u16(&mut bytes, offset, method.class_idx);
            put_u16(&mut bytes, offset + 2, method.proto_idx);
            put_u32(&mut bytes, offset + 4, method.name_idx);
        }
        let test_class = self
            .types
            .iter()
            .position(|value| value == "LTest;")
            .unwrap() as u32;
        let object_class = self
            .types
            .iter()
            .position(|value| value == "Ljava/lang/Object;")
            .unwrap() as u32;
        let source_file = self
            .strings
            .iter()
            .position(|value| value == "Test.java")
            .unwrap() as u32;
        let class_offset = class_defs_off;
        put_u32(&mut bytes, class_offset, test_class);
        put_u32(&mut bytes, class_offset + 4, 1);
        put_u32(&mut bytes, class_offset + 8, object_class);
        put_u32(&mut bytes, class_offset + 12, 0);
        put_u32(&mut bytes, class_offset + 16, source_file);
        put_u32(&mut bytes, class_offset + 20, 0);
        put_u32(&mut bytes, class_offset + 24, class_data_off as u32);
        put_u32(&mut bytes, class_offset + 28, 0);

        let file_size = bytes.len() as u32;
        put_u32(&mut bytes, 32, file_size);
        put_u32(&mut bytes, 36, 0x70);
        put_u32(&mut bytes, 40, 0x1234_5678);
        put_u32(&mut bytes, 56, self.strings.len() as u32);
        put_u32(&mut bytes, 60, string_ids_off as u32);
        put_u32(&mut bytes, 64, self.types.len() as u32);
        put_u32(&mut bytes, 68, type_ids_off as u32);
        put_u32(&mut bytes, 72, self.protos.len() as u32);
        put_u32(&mut bytes, 76, proto_ids_off as u32);
        put_u32(&mut bytes, 88, self.methods.len() as u32);
        put_u32(&mut bytes, 92, method_ids_off as u32);
        put_u32(&mut bytes, 96, 1);
        put_u32(&mut bytes, 100, class_defs_off as u32);
        put_u32(&mut bytes, 104, data_off as u32);
        put_u32(&mut bytes, 108, data.len() as u32);
        bytes[0..8].copy_from_slice(b"dex\n035\0");
        bytes
    }
}

fn parse_descriptor(descriptor: &str) -> (Vec<String>, String) {
    let close = descriptor.find(')').unwrap();
    let parameters = parse_types(&descriptor[1..close]);
    let return_type = descriptor[close + 1..].to_string();
    (parameters, return_type)
}

fn parse_types(mut value: &str) -> Vec<String> {
    let mut result = Vec::new();
    while !value.is_empty() {
        let length = if value.starts_with('L') {
            value.find(';').unwrap() + 1
        } else if value.starts_with('[') {
            let mut length = 1;
            while value.as_bytes().get(length) == Some(&b'[') {
                length += 1;
            }
            if value.as_bytes().get(length) == Some(&b'L') {
                length += value[length..].find(';').unwrap() + 1;
            } else {
                length += 1;
            }
            length
        } else {
            1
        };
        result.push(value[..length].to_string());
        value = &value[length..];
    }
    result
}

fn shorty(parameters: &[String], return_type: &str) -> String {
    std::iter::once(return_type)
        .chain(parameters.iter().map(String::as_str))
        .map(|descriptor| {
            if descriptor.starts_with('L') || descriptor.starts_with('[') {
                'L'
            } else {
                descriptor.chars().next().unwrap()
            }
        })
        .collect()
}

fn align4(value: usize) -> usize {
    (value + 3) & !3
}

fn push_uleb(output: &mut Vec<u8>, mut value: u32) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        output.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn push_u16(output: &mut Vec<u8>, value: u16) {
    output.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(output: &mut Vec<u8>, value: u32) {
    output.extend_from_slice(&value.to_le_bytes());
}

fn put_u16(output: &mut [u8], offset: usize, value: u16) {
    output[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(output: &mut [u8], offset: usize, value: u32) {
    output[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

#[test]
fn executes_const_and_arithmetic_in_a_real_dex() {
    let mut builder = DexBuilder::new("I", vec![0x2012, 0x3112, 0x10b0, 0x000f]);
    builder.registers_size = 2;
    let bytes = builder.build();
    let dex = DexFile::parse(&bytes).unwrap();
    let host = ReqwestHost::new();
    let result = DexEngine::new(&dex, &host)
        .execute("LTest;", "run", Some("()I"), None, Vec::new())
        .unwrap();
    assert_eq!(result, Value::Int(5));
}

#[test]
fn facade_executes_a_dex_package() {
    let mut builder = DexBuilder::new("I", vec![0x4012, 0x000f]);
    builder.registers_size = 1;
    let bytes = builder.build();
    let host = ReqwestHost::new();
    let engine = CompatEngine::from_bytes("fixture.dex", &bytes, &host).unwrap();
    let result = engine
        .execute("LTest;", "run", Some("()I"), None, Vec::new())
        .unwrap();
    assert_eq!(result, Value::Int(4));
}

#[test]
fn intercepts_an_instance_host_call() {
    let mut builder = DexBuilder::new("I", Vec::new());
    let text = builder.intern_string("hello");
    let length = builder.add_method("Ljava/lang/String;", "length", "()I");
    builder.insns = vec![
        0x001a,
        text as u16,
        0x106e,
        length as u16,
        0,
        0x000a,
        0x000f,
    ];
    let bytes = builder.build();
    let dex = DexFile::parse(&bytes).unwrap();
    let host = ReqwestHost::new();
    let result = DexEngine::new(&dex, &host)
        .execute("LTest;", "run", Some("()I"), None, Vec::new())
        .unwrap();
    assert_eq!(result, Value::Int(5));
}

#[test]
fn intercepts_a_static_host_call() {
    let mut builder = DexBuilder::new("Ljava/lang/String;", Vec::new());
    let value_of = builder.add_method("Ljava/lang/String;", "valueOf", "(I)Ljava/lang/String;");
    builder.insns = vec![0x5012, 0x1071, value_of as u16, 0, 0x000c, 0x0011];
    let bytes = builder.build();
    let dex = DexFile::parse(&bytes).unwrap();
    let host = ReqwestHost::new();
    let result = DexEngine::new(&dex, &host)
        .execute(
            "LTest;",
            "run",
            Some("()Ljava/lang/String;"),
            None,
            Vec::new(),
        )
        .unwrap();
    assert_eq!(result, Value::String("5".to_string()));
}

#[test]
fn loads_dex_from_an_apk_archive() {
    let mut builder = DexBuilder::new("I", vec![0x7012, 0x000f]);
    builder.registers_size = 1;
    let dex_bytes = builder.build();
    let mut bytes = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut bytes);
        writer
            .start_file("classes.dex", zip::write::FileOptions::default())
            .unwrap();
        writer.write_all(&dex_bytes).unwrap();
        writer.finish().unwrap();
    }
    let package = Package::from_apk_bytes("fixture.apk", bytes.get_ref()).unwrap();
    assert_eq!(package.kind, PackageKind::Apk);
    assert_eq!(package.dex_files.len(), 1);
}

#[test]
fn rejects_truncated_dex_data() {
    assert!(DexFile::parse(b"dex\n035\0").is_err());
}

#[test]
fn routes_okhttp_style_calls_to_reqwest_on_loopback() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 2048];
        let _ = stream.read(&mut request).unwrap();
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello")
            .unwrap();
    });
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .build()
        .unwrap();
    let host = ReqwestHost::with_client(client).with_private_network(true);
    let request = Value::object("okhttp3.Request")
        .with_field("url", Value::String(format!("http://{}/", address)))
        .with_field("method", Value::String("GET".to_string()));
    let call = Value::object("okhttp3.Call").with_field("request", request);
    let response = wzsource::compat::Host::invoke(
        &host,
        wzsource::compat::HostCall {
            class_name: "Lokhttp3/Call;".to_string(),
            name: "execute".to_string(),
            descriptor: "()Lokhttp3/Response;".to_string(),
            receiver: Some(call),
            args: Vec::new(),
        },
    )
    .unwrap();
    let body = response.field("body_bytes").unwrap();
    assert_eq!(body, Value::Bytes(b"hello".to_vec()));
    server.join().unwrap();
}

#[derive(Clone)]
struct RecordingTransport {
    requests: Arc<Mutex<Vec<HttpRequest>>>,
}

impl HttpTransport for RecordingTransport {
    fn execute(&self, request: HttpRequest) -> anyhow::Result<HttpResponse> {
        self.requests.lock().unwrap().push(request.clone());
        Ok(HttpResponse {
            status: 200,
            headers: BTreeMap::new(),
            body: b"ok".to_vec(),
            url: request.url,
        })
    }
}

#[test]
fn routes_http_through_an_injected_wzread_transport() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let host = ReqwestHost::new().with_transport(RecordingTransport {
        requests: Arc::clone(&requests),
    });
    let response = host
        .execute(HttpRequest::new("GET", "https://example.com/api"))
        .unwrap();
    assert_eq!(response.body, b"ok");
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, "GET");
    assert_eq!(requests[0].url, "https://example.com/api");
}

#[tokio::test]
async fn compat_runtime_discovers_entry_points_and_unloads_idle_packages() {
    let mut builder = DexBuilder::new("I", vec![0x4012, 0x000f]);
    builder.registers_size = 1;
    let create_sources = builder.intern_string("createSources");
    builder.methods[0].name_idx = create_sources;
    let package = Package::from_dex_bytes("fixture.dex", &builder.build()).unwrap();
    let runtime = CompatRuntime::new();
    runtime.register_package("compat:fixture", package).unwrap();
    let src = SourceId::new("compat:fixture");
    let error = runtime.search(&src, "query").await.unwrap_err();
    assert!(error.to_string().contains("operation Search"));
    assert_eq!(SourceRuntime::unload_idle(&runtime, Duration::ZERO), 1);
    assert!(runtime.installed_ids().is_empty());
}

#[tokio::test]
async fn compat_runtime_executes_a_discovered_search_operation() {
    let mut builder = DexBuilder::new("Ljava/lang/String;", Vec::new());
    builder.registers_size = 1;
    let create_sources = builder.intern_string("createSources");
    builder.methods[0].name_idx = create_sources;
    let text = builder.intern_string("result");
    builder.insns = vec![0x001a, text as u16, 0x0011];
    builder.add_code_method(
        "search",
        "(Ljava/lang/String;)Ljava/lang/String;",
        vec![0x001a, text as u16, 0x0011],
        1,
    );
    let package = Package::from_dex_bytes("fixture.dex", &builder.build()).unwrap();
    let runtime = CompatRuntime::new();
    runtime.register_package("compat:fixture", package).unwrap();
    let src = SourceId::new("compat:fixture");
    let page = runtime.search(&src, "query").await.unwrap();
    assert_eq!(page.page, 1);
    assert!(page.data.is_empty());
}
