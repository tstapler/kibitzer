import static org.assertj.core.api.Assertions.assertThat;
import static org.mockito.Mockito.verify;

class OraclesTest {
  @Test
  void junitAssert() {
    assertEquals(3, add(1, 2));
  }

  @Test
  void qualifiedAssert() {
    org.junit.Assert.assertTrue(add(1, 2) == 3);
    Assertions.assertAll(() -> add(1, 2));
  }

  @Test
  void assertjChain() {
    assertThat(add(1, 2)).isEqualTo(3);
  }

  @Test
  void bddAssertj() {
    then(add(1, 2)).isEqualTo(3);
  }

  @Test
  void mockitoVerify() {
    Service mock = mock(Service.class);
    mock.run();
    verify(mock).run();
  }

  @Test
  void mockMvc() throws Exception {
    mockMvc.perform(get("/x")).andExpect(status().isOk());
  }

  @Test
  void restAssured() {
    given().when().get("/x").then().statusCode(200);
  }

  @Test
  void reactor() {
    StepVerifier.create(flux).expectNext(1).verifyComplete();
  }

  @Test
  void thrownRule() {
    thrown.expect(IllegalStateException.class);
    run();
  }

  @Test
  void explicitFail() {
    try {
      run();
      fail("expected");
    } catch (IllegalStateException expected) {
    }
  }

  @Test
  void assertThrows() {
    Assertions.assertThrows(IllegalStateException.class, () -> run());
  }

  @Test
  void truthExpect() {
    expect.that(add(1, 2)).isEqualTo(3);
  }

  @Test
  void awaitility() {
    await().atMost(1, SECONDS).until(() -> done());
  }

  @Test
  void javaAssertStatement() {
    assert add(1, 2) == 3 : "sum";
  }

  @Test
  void guardedThrow() {
    if (add(1, 2) != 3) {
      throw new AssertionError("sum");
    }
  }

  @Test
  void espressoCheck() {
    onView(withId(1)).check(matches(isDisplayed()));
  }
}
