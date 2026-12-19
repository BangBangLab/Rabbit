use super::Kind;
#[derive(Clone, Copy)]
pub(super) struct Sample {
    pub name: &'static str,
    pub tip: &'static str,
    pub initial: &'static str,
}
const fn add(name: &'static str, tip: &'static str, initial: &'static str) -> Sample {
    Sample { name, tip, initial }
}
impl Kind {
    pub(super) fn samples(self) -> &'static [Sample] {
        match self {
            Self::Equation => EQUATIONS,
            Self::Diagram => DIAGRAMS,
        }
    }
}
const EQUATIONS: &[Sample] = &[
    add(
        "分数与根式",
        "分别修改分子、分母和根号中的内容。",
        r"x=\frac{-b\pm\sqrt{b^2-4ac}}{2a}",
    ),
    add(
        "上下标",
        r"用 ^ 添加上标，用 _ 添加下标。多个字符请用花括号包住。",
        r"a_{n+1}=a_n^2+1",
    ),
    add(
        "积分",
        "修改积分号的上下限和被积函数。",
        r"\int_{0}^{1}x^n\,dx=\frac{1}{n+1}",
    ),
    add(
        "求和",
        "修改求和范围或每一项的表达式。",
        r"\sum_{k=1}^{n} k = \frac{n(n+1)}{2}",
    ),
    add(
        "极限",
        "箭头后面是自变量趋近的值。",
        r"\lim_{x\to 0}\frac{\sin x}{x}=1",
    ),
    add(
        "向量与内积",
        "用 vec 标记向量，用 cdot 表示点乘。",
        r"\vec{a}\cdot\vec{b}=|\vec{a}|\,|\vec{b}|\cos\theta",
    ),
    add(
        "矩阵",
        r"用 & 分列，用 \\ 换行。",
        r"A=\begin{bmatrix}
1 & 2 & 3 \\
4 & 5 & 6
\end{bmatrix}",
    ),
    add(
        "多行等式",
        r"把 & 放在要对齐的位置，用 \\ 换行。",
        r"\begin{aligned}
f(x)&=(x+1)^2 \\
    &=x^2+2x+1
\end{aligned}",
    ),
    add(
        "分段函数",
        r"用 & 分隔取值和条件，用 \\ 添加一行。",
        r"f(x)=\begin{cases}
-x & x<0 \\
x & x\ge 0
\end{cases}",
    ),
    add(
        "中文注释",
        r"在 \text{ } 内输入中文说明。",
        r"\text{平均速度}=\frac{\text{路程}}{\text{时间}}",
    ),
    add(
        "概率与统计",
        "替换事件名称或条件。",
        r"P(A\mid B)=\frac{P(B\mid A)P(A)}{P(B)}",
    ),
    add(
        "集合",
        "用花括号和条件描述一个集合。",
        r"S=\{x\in\mathbb{R}\mid x>0\}",
    ),
];

const DIAGRAMS: &[Sample] = &[
    add(
        "快速流程图",
        "每行写一个步骤，会自动用箭头连接。",
        "整理资料\n撰写初稿\n检查并发布",
    ),
    add(
        "条件分支",
        "修改方括号中的步骤和花括号中的条件。",
        r"flowchart TD
    A[撰写草稿] --> B{需要修改吗？}
    B -->|是| C[完善内容]
    C --> B
    B -->|否| D[发布]",
    ),
    add(
        "时序图",
        "修改参与者和冒号后的对话。",
        r"sequenceDiagram
    participant A as 读者
    participant B as 编辑器
    A->>B: 打开文档
    B-->>A: 显示正文
    A->>B: 保存修改",
    ),
    add(
        "思维导图",
        "每缩进一级就会多一层分支。",
        r"mindmap
    root((阅读))
        兴趣
            小说
            旅行
        研究
            历史
            科学",
    ),
    add(
        "饼图",
        "在引号中写分类名，冒号后面写数值。",
        r#"pie showData
    title 本周时间分配
    "阅读" : 30
    "写作" : 50
    "讨论" : 20"#,
    ),
    add(
        "甘特图",
        "修改任务的开始日期和持续天数。",
        r"gantt
    dateFormat YYYY-MM-DD
    axisFormat %m-%d
    section 出版计划
    撰写初稿 :draft, 2027-01-04, 5d
    校对修订 :edit, after draft, 3d
    排版发布 :after edit, 2d",
    ),
    add(
        "时间线",
        "在冒号前后填写时间和事件。",
        r"timeline
    周一 : 收集灵感
    周三 : 完成初稿
    周五 : 发布文章",
    ),
    add(
        "状态图",
        "用箭头连接状态，在冒号后补充条件。",
        r"stateDiagram-v2
    [*] --> Draft
    Draft --> Review : 提交
    Review --> Draft : 退回
    Review --> Done : 通过
    Done --> [*]",
    ),
    add(
        "类图",
        "写出类名、字段和方法，再用箭头连起来。",
        r"classDiagram
    class Book {
        +String title
        +open()
    }
    class Chapter {
        +String text
    }
    Book *-- Chapter",
    ),
    add(
        "实体关系图",
        "修改实体名和关系名称。",
        r#"erDiagram
    AUTHOR ||--o{ BOOK : writes
    BOOK ||--|{ CHAPTER : contains"#,
    ),
];
