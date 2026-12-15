use super::macros::code_enum;

code_enum! {
    /// The four IELTS skills, as stored in every service.
    Skill {
        Listening => "listening",
        Reading => "reading",
        Writing => "writing",
        Speaking => "speaking",
    }
}
