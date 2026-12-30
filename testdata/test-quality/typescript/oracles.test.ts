import { expect, assert, expectTypeOf, assertType } from "vitest";
import request from "supertest";
import { screen, waitFor } from "@testing-library/react";

describe("oracles", () => {
  it("jest expect", () => {
    expect(add(1, 2)).toBe(3);
  });
  it("node assert", () => {
    assert.equal(add(1, 2), 3);
  });
  it("chai should", () => {
    add(1, 2).should.equal(3);
  });
  it("supertest expect", async () => {
    await request(app).get("/").expect(200);
  });
  it("rejects", async () => {
    await expect(run()).rejects.toThrow();
  });
  it("type level", () => {
    expectTypeOf(add).returns.toEqualTypeOf<number>();
    assertType<number>(add(1, 2));
  });
  it("ts-expect-error is a compile-time check", () => {
    // @ts-expect-error add takes numbers
    add("a", 2);
  });
  it("testing library query throws when missing", () => {
    render(<Foo />);
    screen.getByText("hello");
  });
  it("waitFor", async () => {
    await waitFor(() => check());
  });
  it("guarded throw", () => {
    if (add(1, 2) !== 3) throw new Error("bad sum");
  });
  it("fc.assert", () => {
    fc.assert(fc.property(fc.integer(), (n) => n === n));
  });
  it("sinon mock verify", () => {
    const mock = sinon.mock(obj);
    mock.verify();
  });
});
