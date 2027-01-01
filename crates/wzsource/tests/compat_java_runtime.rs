use std::io::{Cursor, Write};
use wzsource::compat::{CompatEngine, JavaEngine, Package, ReqwestHost, Value};

#[derive(Clone)]
enum Entry {
    Utf8(String),
    Class(u16),
    String(u16),
    NameAndType(u16, u16),
    MethodRef(u16, u16),
}

struct JavaBuilder {
    entries: Vec<Entry>,
    this_class: u16,
    super_class: u16,
    code_name: u16,
    run_name: u16,
    run_descriptor: u16,
    code: Vec<u8>,
}

impl JavaBuilder {
    fn new(return_type: &str) -> Self {
        let mut builder = Self {
            entries: Vec::new(),
            this_class: 0,
            super_class: 0,
            code_name: 0,
            run_name: 0,
            run_descriptor: 0,
            code: Vec::new(),
        };
        let test_name = builder.utf8("Test");
        builder.this_class = builder.class(test_name);
        let object_name = builder.utf8("java/lang/Object");
        builder.super_class = builder.class(object_name);
        builder.code_name = builder.utf8("Code");
        builder.run_name = builder.utf8("run");
        builder.run_descriptor = builder.utf8(&format!("(){}", return_type));
        builder
    }

    fn utf8(&mut self, value: &str) -> u16 {
        self.entries.push(Entry::Utf8(value.to_string()));
        self.entries.len() as u16
    }

    fn class(&mut self, name: u16) -> u16 {
        self.entries.push(Entry::Class(name));
        self.entries.len() as u16
    }

    fn string(&mut self, value: &str) -> u16 {
        let utf8 = self.utf8(value);
        self.entries.push(Entry::String(utf8));
        self.entries.len() as u16
    }

    fn method_ref(&mut self, class_name: &str, name: &str, descriptor: &str) -> u16 {
        let class_name = self.utf8(class_name);
        let class = self.class(class_name);
        let name = self.utf8(name);
        let descriptor = self.utf8(descriptor);
        self.entries.push(Entry::NameAndType(name, descriptor));
        let name_and_type = self.entries.len() as u16;
        self.entries.push(Entry::MethodRef(class, name_and_type));
        self.entries.len() as u16
    }

    fn build(self) -> Vec<u8> {
        let mut output = Vec::new();
        output.extend_from_slice(&0xcafe_babeu32.to_be_bytes());
        output.extend_from_slice(&0u16.to_be_bytes());
        output.extend_from_slice(&52u16.to_be_bytes());
        output.extend_from_slice(&((self.entries.len() + 1) as u16).to_be_bytes());
        for entry in &self.entries {
            match entry {
                Entry::Utf8(value) => {
                    output.push(1);
                    output.extend_from_slice(&(value.len() as u16).to_be_bytes());
                    output.extend_from_slice(value.as_bytes());
                }
                Entry::Class(index) => {
                    output.push(7);
                    output.extend_from_slice(&index.to_be_bytes());
                }
                Entry::String(index) => {
                    output.push(8);
                    output.extend_from_slice(&index.to_be_bytes());
                }
                Entry::NameAndType(name, descriptor) => {
                    output.push(12);
                    output.extend_from_slice(&name.to_be_bytes());
                    output.extend_from_slice(&descriptor.to_be_bytes());
                }
                Entry::MethodRef(class, name_and_type) => {
                    output.push(10);
                    output.extend_from_slice(&class.to_be_bytes());
                    output.extend_from_slice(&name_and_type.to_be_bytes());
                }
            }
        }
        output.extend_from_slice(&0x0021u16.to_be_bytes());
        output.extend_from_slice(&self.this_class.to_be_bytes());
        output.extend_from_slice(&self.super_class.to_be_bytes());
        output.extend_from_slice(&0u16.to_be_bytes());
        output.extend_from_slice(&0u16.to_be_bytes());
        output.extend_from_slice(&1u16.to_be_bytes());
        output.extend_from_slice(&0x0009u16.to_be_bytes());
        output.extend_from_slice(&self.run_name.to_be_bytes());
        output.extend_from_slice(&self.run_descriptor.to_be_bytes());
        output.extend_from_slice(&1u16.to_be_bytes());
        output.extend_from_slice(&self.code_name.to_be_bytes());
        let mut code_attribute = Vec::new();
        code_attribute.extend_from_slice(&16u16.to_be_bytes());
        code_attribute.extend_from_slice(&16u16.to_be_bytes());
        code_attribute.extend_from_slice(&(self.code.len() as u32).to_be_bytes());
        code_attribute.extend_from_slice(&self.code);
        code_attribute.extend_from_slice(&0u16.to_be_bytes());
        code_attribute.extend_from_slice(&0u16.to_be_bytes());
        output.extend_from_slice(&(code_attribute.len() as u32).to_be_bytes());
        output.extend_from_slice(&code_attribute);
        output.extend_from_slice(&0u16.to_be_bytes());
        output
    }
}

#[test]
fn executes_java_bytecode_without_a_jvm() {
    let mut builder = JavaBuilder::new("I");
    builder.code = vec![0x10, 0x05, 0xac];
    let bytes = builder.build();
    let host = ReqwestHost::new();
    let engine = JavaEngine::from_class_bytes(vec![bytes], &host).unwrap();
    let result = engine
        .execute("Test", "run", Some("()I"), None, Vec::new())
        .unwrap();
    assert_eq!(result, Value::Int(5));
}

#[test]
fn routes_java_static_host_calls() {
    let mut builder = JavaBuilder::new("Ljava/lang/String;");
    let value_of = builder.method_ref("java/lang/String", "valueOf", "(I)Ljava/lang/String;");
    builder.code = vec![
        0x10,
        0x05,
        0xb8,
        (value_of >> 8) as u8,
        value_of as u8,
        0xb0,
    ];
    let bytes = builder.build();
    let host = ReqwestHost::new();
    let engine = JavaEngine::from_class_bytes(vec![bytes], &host).unwrap();
    let result = engine
        .execute(
            "Test",
            "run",
            Some("()Ljava/lang/String;"),
            None,
            Vec::new(),
        )
        .unwrap();
    assert_eq!(result, Value::String("5".to_string()));
}

#[test]
fn routes_java_instance_host_calls() {
    let mut builder = JavaBuilder::new("I");
    let text = builder.string("hello");
    let length = builder.method_ref("java/lang/String", "length", "()I");
    builder.code = vec![
        0x12,
        text as u8,
        0xb6,
        (length >> 8) as u8,
        length as u8,
        0xac,
    ];
    let bytes = builder.build();
    let host = ReqwestHost::new();
    let engine = JavaEngine::from_class_bytes(vec![bytes], &host).unwrap();
    let result = engine
        .execute("Test", "run", Some("()I"), None, Vec::new())
        .unwrap();
    assert_eq!(result, Value::Int(5));
}

#[test]
fn loads_java_classes_from_a_jar() {
    let mut builder = JavaBuilder::new("I");
    builder.code = vec![0x10, 0x07, 0xac];
    let class_bytes = builder.build();
    let mut bytes = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut bytes);
        writer
            .start_file("Test.class", zip::write::FileOptions::default())
            .unwrap();
        writer.write_all(&class_bytes).unwrap();
        writer.finish().unwrap();
    }
    let package = Package::from_jar_bytes("fixture.jar", bytes.get_ref()).unwrap();
    let host = ReqwestHost::new();
    let engine = CompatEngine::new(package, &host);
    let result = engine
        .execute("Test", "run", Some("()I"), None, Vec::new())
        .unwrap();
    assert_eq!(result, Value::Int(7));
}

#[test]
fn resolves_class_constants_for_new() {
    let mut builder = JavaBuilder::new("Ljava/lang/Object;");
    let class_index = builder.this_class;
    builder.code = vec![0xbb, (class_index >> 8) as u8, class_index as u8, 0xb0];
    let bytes = builder.build();
    let host = ReqwestHost::new();
    let engine = JavaEngine::from_class_bytes(vec![bytes], &host).unwrap();
    let result = engine
        .execute(
            "Test",
            "run",
            Some("()Ljava/lang/Object;"),
            None,
            Vec::new(),
        )
        .unwrap();
    assert!(matches!(result, Value::Object(ref object) if object.class_name == "LTest;"));
}

#[test]
fn rejects_invalid_class_files() {
    assert!(wzsource::compat::JavaClass::parse(b"not a class").is_err());
}
