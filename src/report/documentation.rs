use nieve_frontend::documentation::Topic;

pub(crate) fn list(topics: &[Topic]) {
    for topic in topics {
        println!("{:<22} {}", topic.id, topic.title);
    }
}

pub(crate) fn print(topic: &Topic) {
    println!("{} ({})\n", topic.title, topic.id);
    print!("{}", topic.markdown.trim_start());
}
