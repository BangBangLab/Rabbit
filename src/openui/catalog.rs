//! Official OpenUI component positional argument mapping (`openuiLibrary`
//! and `openuiChatLibrary` from `thesysdev/openui`, plus spec doc shorthands).
use super::ast::Value;
use std::collections::BTreeMap;

/// Map positional call arguments to named component props according to the
/// official OpenUI library schema order.
pub fn bind_props(component: &str, args: &[Value]) -> BTreeMap<String, Value> {
    // Card supports both `openuiLibrary` (children, variant, direction, gap, align, justify, wrap)
    // and `openuiChatLibrary` (children, sources).
    if component == "Card" {
        let mut map = BTreeMap::new();
        if let Some(children) = args.first() {
            map.insert("children".into(), children.clone());
        }
        if let Some(second) = args.get(1) {
            if matches!(second, Value::Array(_)) {
                map.insert("sources".into(), second.clone());
                return map;
            }
            map.insert("variant".into(), second.clone());
        }
        for (idx, name) in ["direction", "gap", "align", "justify", "wrap"]
            .into_iter()
            .enumerate()
        {
            if let Some(v) = args.get(idx + 2)
                && !matches!(v, Value::Null)
            {
                map.insert(name.into(), v.clone());
            }
        }
        return map;
    }

    // Col accepts both official `(label, data[], type?)` and row-oriented `(label, type)`.
    if component == "Col" {
        let mut map = BTreeMap::new();
        if let Some(label) = args.first()
            && !matches!(label, Value::Null)
        {
            map.insert("label".into(), label.clone());
        }
        if let Some(second) = args.get(1) {
            if matches!(second, Value::String(_)) {
                map.insert("type".into(), second.clone());
            } else if !matches!(second, Value::Null) {
                map.insert("data".into(), second.clone());
            }
        }
        if let Some(third) = args.get(2)
            && !matches!(third, Value::Null)
        {
            map.insert("type".into(), third.clone());
        }
        return map;
    }

    // PieChart accepts both `(labels, values, variant?, appearance?)` and `(slices, variant?)`.
    if component == "PieChart"
        && let Some(Value::Array(items)) = args.first()
        && items
            .first()
            .and_then(Value::as_element)
            .is_some_and(|e| e.kind == "Slice")
    {
        let mut map = BTreeMap::new();
        map.insert("slices".into(), args[0].clone());
        if let Some(v) = args.get(1)
            && !matches!(v, Value::Null)
        {
            map.insert("variant".into(), v.clone());
        }
        if let Some(v) = args.get(2)
            && !matches!(v, Value::Null)
        {
            map.insert("appearance".into(), v.clone());
        }
        return map;
    }

    let names: &[&str] = match component {
        // Layout
        "Stack" | "Row" | "Grid" => &["children", "direction", "gap", "align", "justify", "wrap"],
        "Tabs" => &["items"],
        "TabItem" => &["value", "trigger", "content"],
        "Accordion" => &["items"],
        "AccordionItem" => &["value", "trigger", "content"],
        "SectionBlock" => &["sections", "isFoldable"],
        "SectionItem" => &["value", "trigger", "content"],
        "Steps" => &["items"],
        "StepsItem" => &["title", "details"],
        "Carousel" => &["children", "variant"],
        "Separator" | "Divider" => &["orientation", "decorative"],
        "Modal" => &["title", "open", "children", "size"],

        // Content
        "CardHeader" | "Header" => &["title", "subtitle"],
        "InlineHeader" => &["heading", "description"],
        "TextContent" => &["text", "size"],
        "MarkDownRenderer" => &["textMarkdown", "variant"],
        "Callout" => &["variant", "title", "description", "visible"],
        "TextCallout" => &["variant", "title", "description"],
        "CodeBlock" => &["language", "codeString"],
        "Image" => &["alt", "src"],
        "ImageBlock" => &["src", "alt"],
        "ImageGallery" => &["images"],
        "Tag" | "Badge" => &["text", "icon", "size", "variant"],
        "TagBlock" => &["tags", "size"],
        "Icon" => &["name", "category"],
        "ListBlock" => &["items", "variant", "size"],
        "ListItem" => &["title", "subtitle", "image", "actionLabel", "action"],
        "EntityList" => &["rows", "size", "header", "footer"],
        "FollowUpBlock" => &["items"],
        "FollowUpItem" => &["text"],

        // Buttons
        "Button" => &["label", "action", "variant", "type", "size"],
        "Buttons" => &["buttons", "direction"],
        "IconButton" => &["name", "icon", "action", "variant", "size", "shape"],

        // Card blocks & inline building blocks
        "SnippetCardBlock" => &["items", "layout", "responsive", "action", "gap"],
        "SnippetCardItem" => &["id", "lhs", "rhs"],
        "OverviewCardBlock" => &["items", "layout", "responsive", "action", "gap"],
        "OverviewCardItem" => &["id", "top", "bottom"],
        "ContextCardBlock" => &["items", "layout", "responsive", "action", "gap"],
        "ContextCardItem" => &["id", "title", "body", "bgColor", "bgImageSrc", "bgImageAlt"],
        "CompositeCardBlock" => &["items", "layout", "responsive", "action", "gap"],
        "CompositeCardItem" => &["id", "header", "body", "footer"],
        "VisualCardBlock" => &["items", "layout", "responsive", "action", "gap"],
        "VisualCardItem" => &["body", "id", "bgImageSrc", "tag", "bgImageAlt"],
        "Text" | "BoldText" => &["variant", "value", "subtext", "subtextVariant", "size"],
        "IconText" => &[
            "icon",
            "iconVariant",
            "iconSize",
            "title",
            "subtitle",
            "bold",
            "layout",
        ],
        "ImageText" => &[
            "src",
            "alt",
            "title",
            "subtitle",
            "bold",
            "layout",
            "imageSize",
        ],
        "ImageTextLarge" => &["src", "alt", "title", "subtitle", "bold"],
        "MetricIndicatorInline" => &["value", "subtext", "trend"],
        "MetricIndicatorWithStrikethrough" => &["value", "subtext", "previousValue", "trend"],
        "Metric" | "Stat" | "KPI" => &["label", "value", "delta"],
        "Progress" => &["label", "value", "max"],

        // Tables
        "Table" => &["columns", "rows"],
        "Col" => &["label", "data", "type"],
        "EditableTable" => &["name", "columns", "data"],

        // Charts
        "BarChart" | "BarChartCondensed" => &[
            "labels",
            "series",
            "variant",
            "xLabel",
            "yLabel",
            "height",
            "stackGroups",
        ],
        "HorizontalBarChart" => &["labels", "series", "variant", "xLabel", "yLabel"],
        "LineChart" | "LineChartCondensed" | "AreaChart" | "AreaChartCondensed" => {
            &["labels", "series", "variant", "xLabel", "yLabel", "height"]
        }
        "RadarChart" => &["labels", "series"],
        "Series" => &["category", "values"],
        "PieChart" => &["labels", "values", "variant", "appearance"],
        "RadialChart" | "SingleStackedBarChart" => &["labels", "values"],
        "Slice" => &["category", "value"],
        "ScatterChart" => &["datasets", "xLabel", "yLabel"],
        "ScatterSeries" => &["name", "points"],
        "Point" => &["x", "y", "z"],

        // Forms
        "Form" => &["name", "buttons", "fields"],
        "FormControl" => &["label", "input", "hint"],
        "Label" => &["text"],
        "Input" => &["name", "placeholder", "type", "rules", "value"],
        "TextArea" => &["name", "placeholder", "rows", "rules", "value"],
        "Select" => &["name", "items", "placeholder", "rules", "value", "size"],
        "SelectItem" => &["value", "label"],
        "DatePicker" => &["name", "mode", "rules", "value"],
        "Slider" => &[
            "name",
            "variant",
            "min",
            "max",
            "step",
            "defaultValue",
            "label",
            "rules",
            "value",
        ],
        "CheckBoxGroup" => &["name", "items", "rules", "value"],
        "CheckBoxItem" => &["label", "description", "name", "defaultChecked"],
        "RadioGroup" => &["name", "items", "rules", "defaultValue", "value"],
        "RadioItem" => &["label", "description", "value"],
        "SwitchGroup" => &["name", "items", "variant", "value"],
        "SwitchItem" => &["label", "description", "name", "defaultChecked"],
        "Chips" => &["name", "type", "items", "rules", "defaultValue"],
        "ChipItem" => &["value", "label", "icon", "disabled"],
        "OptionCards" => &["name", "type", "items", "rules", "defaultValue"],
        "OptionCard" => &["value", "title", "subtitle", "topContent", "disabled"],

        _ => &[],
    };

    let mut map = BTreeMap::new();
    for (idx, &key) in names.iter().enumerate() {
        if let Some(val) = args.get(idx)
            && !matches!(val, Value::Null)
        {
            map.insert(key.into(), val.clone());
        }
    }
    map
}
