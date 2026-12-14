import assert from "node:assert/strict";
import { test } from "node:test";
import { runInNewContext } from "node:vm";
import { calculate } from "./calculator.ts";

test("respects precedence, grouping, and right-associative powers", () => {
  for (const [expression, expected] of [
    ["1+1", "2"], ["2+3*4", "14"], ["(2+3)*4", "20"],
    ["2^3^2", "512"], ["-2^2", "-4"], ["2^-2", "0.25"],
    ["20% * 150", "30"], ["6 ÷ 2 × 3", "9"], ["1+1 =", "2"],
  ]) {
    const result = calculate(expression);
    assert.equal(result?.kind, "result", expression);
    if (result?.kind === "result") assert.equal(result.value, expected, expression);
  }
});

test("formats floating-point results without exposing rounding noise", () => {
  for (const [expression, expected] of [["0.1+0.2", "0.3"], ["1e-7 * 2", "2e-7"], ["-0 * 1", "0"]]) {
    const result = calculate(expression);
    assert.equal(result?.kind, "result");
    if (result?.kind === "result") assert.equal(result.value, expected);
  }
});

test("incomplete or malformed input never returns a partial answer", () => {
  for (const expression of ["1+", "(2+3", "2**", "1..2+3", "2 3+1", "1+1=3"]) {
    assert.notEqual(calculate(expression)?.kind, "result", expression);
    assert.notEqual(calculate(expression), null, expression);
  }
});

test("undefined arithmetic is an error rather than Infinity or NaN", () => {
  for (const expression of ["1/0", "0/0", "(-1)^0.5", "10^10000"]) {
    assert.equal(calculate(expression)?.kind, "error", expression);
  }
});

test("ordinary search and executable input are never evaluated as arithmetic", () => {
  for (const query of ["", "Slack", "2026", "report1+1.txt", "/tmp/1+1", "$ echo 1+1", "Math.random()", "alert(1)"]) {
    assert.equal(calculate(query), null, query);
  }
});

test("oversized or deeply nested expressions terminate without a result", () => {
  assert.equal(calculate("1+".repeat(1000) + "1")?.kind, "error");
  assert.equal(calculate("(".repeat(100) + "1+1" + ")".repeat(100))?.kind, "error");
});

test("native expression preserves percentage, signed power, and exponent semantics", () => {
  for (const [expression, expected] of [
    ["100+10%", 100.1], ["-2^2", -4], ["2^3^2", 512],
    ["2^-2", 0.25], ["1e-7*2", 0.0000002], ["(2+3)*4", 20],
  ] as const) {
    const result = calculate(expression);
    assert.equal(result?.kind, "result");
    if (result?.kind === "result") {
      // An independent evaluator checks the serialized arithmetic, not our parser.
      const value = runInNewContext(result.nativeExpression.replace(/\^/g, "**"), {}, { timeout: 50 });
      assert.equal(value, expected, expression);
    }
  }
});
