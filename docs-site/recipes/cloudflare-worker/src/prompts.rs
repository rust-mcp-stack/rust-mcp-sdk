use rust_mcp_sdk::macros::mcp_prompt;

#[mcp_prompt(
    name = "friendly-greeting",
    title = "Friendly Greeting",
    description = "Generate a warm, personalized greeting",
    messages = [
        (role = "user",
         content = "Write a short, warm greeting for {name}. Mention one thing that makes them awesome."),
        (role = "assistant",
         content = "Hi {name}! It is great to have you here."),
    ]
)]
#[derive(Debug)]
pub(crate) struct FriendlyGreeting {
    #[prompt_argument(title = "Name", description = "Who to greet", default = "friend")]
    pub(crate) name: String,
}
