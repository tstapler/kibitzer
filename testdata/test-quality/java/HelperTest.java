class HelperTest {
  private void assertSum(int n) {
    assertEquals(n, add(1, 2));
  }

  private void unrelated() {
    add(1, 2);
  }

  private void outer() {
    inner();
  }

  private void inner() {
    assertTrue(true);
  }

  private void depth1() { depth2(); }
  private void depth2() { depth3(); }
  private void depth3() { assertTrue(true); }

  @Test
  void callsAssertionHelper() {
    assertSum(3);
  }

  @Test
  void callsThisHelper() {
    this.assertSum(3);
  }

  @Test
  void callsHelperThatNeverAsserts() {
    unrelated();
  }

  @Test
  void twoHops() {
    outer();
  }

  @Test
  void threeHopsStaysFlagged() {
    depth1();
  }

  @Test
  void unresolvedVerifyAll() {
    checkEverything(add(1, 2));
  }

  @Test
  void rethrowInCatchIsPropagation() throws Exception {
    try {
      run();
    } catch (Exception e) {
      if (e != null) throw e;
    }
  }

  @Test
  void overloaded() {
    overloaded(true);
  }

  private void overloaded(boolean flag) {
    assertTrue(flag);
  }

  @Test
  void overloadPickedByArity() {
    wrong(1, 2);
  }

  private void wrong(int a) {
    assertTrue(a > 0);
  }

  private void wrong(int a, int b) {
    add(a, b);
  }

  @Test
  void varargsHelperIsAnOverload() {
    spread(1, 2, 3, 4);
  }

  private void spread(int first, int... rest) {
    assertTrue(first > 0);
  }

  @Test
  void spread() {
    spread(1);
  }
}
