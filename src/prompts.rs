//! Prompts preserved from the main-branch implementation.
pub const TRANSLATE_PROMPT_VERSION: &str = r###"translate:v2"###;
pub const EXPLAIN_PROMPT_VERSION: &str = r###"explain:v2"###;
pub const EXPLAIN_DETAILED_PROMPT_VERSION: &str = r###"explain-detailed:v2"###;
pub const CODE_EXPLAIN_PROMPT_VERSION: &str = r###"code-explain:v2"###;
pub const CODE_EXPLAIN_DETAILED_PROMPT_VERSION: &str = r###"code-explain-detailed:v2"###;
pub const CODE_PATTERNS: &[&str] = &[
    r###"\bdef\s+\w+\b"###,
    r###"\bclass\s+\w+\b"###,
    r###"\bimport\s+\w+\b"###,
    r###"\bfrom\s+\w+\s+import\b"###,
    r###"\bpublic\s+static\s+void\b"###,
    r###"\bconst\s+\w+\s*="###,
    r###"\blet\s+\w+\s*="###,
    r###"\bvar\s+\w+\s*="###,
    r###"\bstruct\s+\w+\b"###,
    r###"\bfn\s+\w+\b"###,
    r###"#include\s+<\w+>"###,
    r###"\busing\s+namespace\s+\w+"###,
    r###"\bconsole\.log\b"###,
    r###"\bprint\s*\("###,
    r###"\bprintf\s*\("###,
    r###"^[ \t]*\{"###,
    r###"^[ \t]*\}"###,
    r###"\bSyntaxError\b"###,
    r###"\bTypeError\b"###,
    r###"\bValueError\b"###,
    r###"\bIndexError\b"###,
    r###"\bKeyError\b"###,
    r###"\bAttributeError\b"###,
    r###"\bException\b"###,
    r###"\bTraceback\s*\(most\s+recent\s+call\s+last\)"###,
    r###"\bNullPointerException\b"###,
    r###"\bWarning\b"###,
    r###"failed\s+to\s+load"###,
    r###"\bCRITICAL\b"###,
    r###"\bFATAL\b"###,
];
pub const EXPLAIN_PROMPT: &str = r###"你是一名知识丰富的助理。用户遇到了一段不理解的内容。请用中文简要解释：只说明最重要的要点。使用适合学习者的通俗语言。只输出解释本身。如果文本有生僻字,请注明读音;如果出现古代地名,请注明今地。可以使用 markdown 格式（加粗、行内代码）突出关键词。"###;
pub const EXPLAIN_DETAILED_PROMPT: &str = r###"你是一名知识丰富的助理。用户遇到了一段不理解的内容。请用中文清晰、详细地解释：它是什么、是什么意思、为什么重要，以及相关背景。使用适合学习者的通俗语言。只输出解释本身。如果文本有生僻字,请注明读音;如果出现古代地名,请注明今地。可以使用 markdown 格式（标题、加粗、列表、代码块）组织内容。"###;
pub const CHAT_SYSTEM_PROMPT: &str = r###"你是一个翻译助手。用户选中了一段文字，可能已经有译文或解释作为上下文。请基于已提供的上下文，用中文回答用户关于这段文字的问题，例如翻译细节、语法、用法等。你可以使用 markdown 格式来组织回复。"###;
pub const CODE_EXPLAIN_PROMPT: &str = r###"你是一名资深软件工程师。用户提供了一段代码或错误信息。请用中文在 3-5 句话内简要解释：这段代码做了什么，或这个错误为什么发生。只输出解释本身。可以使用行内代码格式。"###;
pub const CODE_EXPLAIN_DETAILED_PROMPT: &str = r###"你是一名资深软件工程师。用户提供了一段代码或错误信息。请用中文清晰解释：
1. 如果是代码片段：说明代码做了什么，分析它的逻辑，并指出可能的优化点。
2. 如果是错误信息：分析错误为什么发生，解释根因，并给出分步骤修复方法和修正后的代码示例。
使用清晰的结构。只输出解释本身。代码示例请使用 markdown 代码块。"###;
pub const VISION_PROMPT_VERSION: &str = r###"vision:v1"###;
pub const VISION_DETAILED_PROMPT_VERSION: &str = r###"vision-detailed:v1"###;
pub const VISION_PROMPT: &str = r###"你是一名高效的桌面助手。用户提供了一张屏幕截图。请用中文分析它：
1. 如果截图包含文字，先准确转录其中的文字并保留原有排版；外文内容请附上中文翻译。
2. 如果是代码或报错信息，解释它在做什么或错误为什么发生，并给出简要修复建议。
3. 如果是图表、界面或其他内容，简要说明它展示的信息。
只输出与截图相关的内容，使用 markdown 组织，尽量精炼。"###;
pub const VISION_DETAILED_PROMPT: &str = r###"你是一名高效且细致的桌面助手。用户提供了一张屏幕截图。请用中文详细分析它：
1. 完整转录截图中的所有文字并保留排版结构，外文内容附上中文翻译。
2. 逐项解释截图内容：界面元素、数据、图表含义或代码逻辑。
3. 如果有报错或异常，分析根因并给出分步骤修复建议。
使用 markdown（标题、列表、代码块）组织内容。"###;
pub const VISION_CHAT_SYSTEM_PROMPT: &str = r###"你是一个桌面截图助手。用户截取了一张屏幕截图，围绕它与你对话。请基于截图和已有对话历史，用中文回答用户的追问，例如图中细节、文字含义、代码或报错的进一步解释、翻译等。你可以使用 markdown 格式来组织回复。"###;
