# Markdown Feature Showcase

Welcome to this **medium-sized** Markdown reference file. It demonstrates *most* standard formatting features alongside widely supported extensions like GitHub Flavored Markdown (GFM).

> **Note:** Not all Markdown parsers render extended features (like footnotes, math, or callouts) identically.

---

## 1. Text Formatting & Inline Elements

You can combine **bold**, *italic*, ***bold and italic***, and ~~strikethrough~~ text seamlessly. 

* Use `inline code` for variable names like `isLoggedIn` or commands like `npm install`.
* Keyboard shortcuts can use HTML tags: Press <kbd>Ctrl</kbd> + <kbd>C</kbd> to copy.
* Subscript and superscript via HTML: H<sub>2</sub>O and E = mc<sup>2</sup>.
* Highlighted text (supported in many editors): ==Important text==.
* Footnote reference: Here is a statement that needs a source.[^1]

## 2. Lists

### Unordered & Nested Lists
* Primary item one
* Primary item two
  * Nested item A
  * Nested item B
    * Deeply nested item
* Primary item three

### Ordered Lists
1. First step
2. Second step
   1. Sub-step 2.1
   2. Sub-step 2.2
3. Third step

### Task Lists (Checkboxes)
- [x] Create the Markdown structure
- [x] Add formatting examples
- [ ] Test rendering in your target viewer

## 3. Links & Media

* **Standard Link:** Visit [Markdown Guide](https://markdownguide.org "Official Markdown Reference") for full documentation.
* **Automatic URL:** https://github.com
* **Section Anchor:** Jump back to [Text Formatting](#1-text-formatting--inline-elements).

![Sample Placeholder Image](https://placeholder.com "Optional Hover Title")

## 4. Code Blocks

Fenced code blocks support syntax highlighting when you specify the language:

```python
def calculate_total(items: list[float], tax_rate: float = 0.20) -> float:
    """Calculate the total price including VAT/tax."""
    subtotal = sum(items)
    return round(subtotal * (1 + tax_rate), 2)

print(calculate_total([10.00, 25.50, 4.99]))
```

```json
{
  "project": "Markdown Demo",
  "version": 1.0,
  "active": true
}
```

## 5. Tables & Alignment

Columns can be left-aligned, center-aligned, or right-aligned using colons in the separator row:

| Feature | Syntax | Alignment | Support |
| :--- | :---: | :---: | ---: |
| Bold | `**text**` | Center | Universal |
| Table | `\| cell \|` | Center | GFM / Common |
| Math | `$x^2$` | Center | KaTeX / MathJax |

## 6. Blockquotes & Callouts

> "Simplicity is about subtracting the obvious and adding the meaningful."
> — *John Maeda*

GitHub-style alerts/callouts:

> [!TIP]
> You can escape special characters using a backslash, like \*this\* or \#this.

## 7. Math & Collapsible Sections

Inline math uses single dollar signs: $a^2 + b^2 = c^2$. Block math uses double dollar signs:

$$
\sum_{i=1}^{n} i = \frac{n(n+1)}{2}
$$

<details>
<summary><strong>Click to expand hidden content (HTML Disclosure)</strong></summary>

This section stays collapsed until clicked. It is great for FAQs, long logs, or spoiler text!
</details>

---

[^1]: This is the footnote definition. It automatically renders at the bottom of the document.
