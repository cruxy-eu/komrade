use super::macros::newtype_string;

newtype_string!(AgentModel);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_harness_model_name_is_a_model() {
        assert_eq!(
            AgentModel::from("claude-opus-5-5").as_str(),
            "claude-opus-5-5"
        );
        assert_eq!(AgentModel::from("opus").to_string(), "opus");
    }
}
