class SixVacuousTest {
  @Test void v1() {}
  @Test void v2() { compute(); }
  @Test void v3() { int r = compute(); }
  @Test void v4() { System.out.println(compute()); }
  @Test void v5() { try { compute(); } catch (Exception e) {} }
  @ParameterizedTest @ValueSource(ints = {1, 2}) void v6(int n) { compute(); }
}
