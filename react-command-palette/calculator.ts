export type Calculation =
  | { kind: "result"; value: string; nativeExpression: string }
  | { kind: "incomplete" }
  | { kind: "error"; message: string };

type Operand = { value: number; input: string };

// Parse once for both evaluation and native handoff. Fully parenthesized output
// preserves our precedence and percentage semantics in Apple's Calculator.
export function calculate(query: string): Calculation | null {
  const source = query.trim().replace(/×/g, "*").replace(/÷/g, "/").replace(/−/g, "-");
  if (!/^[\d.(+\-]/.test(source) || !/\d/.test(source)
    || !/^[\d\s.eE+\-*/^%()=]+$/.test(source)
    || !/[+\-*/^%()=]/.test(source)) return null;
  if (source.length > 512) return { kind: "error", message: "Expression too long" };

  const expression = source.replace(/=\s*$/, "");
  const number = /(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+\-]?\d+)?/y;
  let position = 0;
  let depth = 0;
  const incomplete = Symbol("incomplete");
  const invalid = Symbol("invalid");
  const undefinedResult = Symbol("undefined");
  const peek = () => {
    while (/\s/.test(expression[position] ?? "") && position < expression.length) position++;
    return expression[position];
  };

  function primary(): Operand {
    let operand: Operand;
    if (peek() === "(") {
      position++;
      operand = sum();
      if (peek() !== ")") throw peek() === undefined ? incomplete : invalid;
      position++;
    } else {
      if (peek() === undefined) throw incomplete;
      number.lastIndex = position;
      const match = number.exec(expression);
      if (!match) throw invalid;
      const value = Number(match[0]);
      if (!Number.isFinite(value)) throw undefinedResult;
      const [mantissa, exponent] = match[0].toLowerCase().split("e");
      const power = Number(exponent);
      const input = exponent === undefined ? mantissa
        : `(${mantissa}*(10^${power < 0 ? `(0-${-power})` : power}))`;
      operand = { value, input };
      position = number.lastIndex;
    }
    while (peek() === "%") {
      position++;
      operand = { value: operand.value / 100, input: `(${operand.input}/100)` };
    }
    return operand;
  }

  // Exponentiation binds more tightly than unary minus and associates right.
  function unary(): Operand {
    if (++depth > 64) throw invalid;
    const token = peek();
    let operand: Operand;
    if (token === "+" || token === "-") {
      position++;
      operand = unary();
      if (token === "-") operand = { value: -operand.value, input: `(0-${operand.input})` };
    } else {
      operand = primary();
      if (peek() === "^") {
        position++;
        const right = unary();
        operand = { value: operand.value ** right.value, input: `(${operand.input}^${right.input})` };
      }
    }
    depth--;
    return operand;
  }

  function product(): Operand {
    let operand = unary();
    while (peek() === "*" || peek() === "/") {
      const operator = expression[position++];
      const right = unary();
      if (operator === "/" && right.value === 0) throw undefinedResult;
      operand = {
        value: operator === "*" ? operand.value * right.value : operand.value / right.value,
        input: `(${operand.input}${operator}${right.input})`,
      };
    }
    return operand;
  }

  function sum(): Operand {
    let operand = product();
    while (peek() === "+" || peek() === "-") {
      const operator = expression[position++];
      const right = product();
      operand = {
        value: operator === "+" ? operand.value + right.value : operand.value - right.value,
        input: `(${operand.input}${operator}${right.input})`,
      };
    }
    return operand;
  }

  try {
    const { value, input } = sum();
    if (peek() !== undefined) throw invalid;
    if (!Number.isFinite(value)) throw undefinedResult;
    return { kind: "result", value: String(Number(value.toPrecision(12))), nativeExpression: input };
  } catch (error) {
    if (error === incomplete) return { kind: "incomplete" };
    return { kind: "error", message: error === undefinedResult ? "Undefined result" : "Invalid expression" };
  }
}
