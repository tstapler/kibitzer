package calc

import "testing"

func TestPalindromeYes(t *testing.T) {
	got := IsPalindrome("racecar")
	if !got {
		t.Errorf("IsPalindrome(%q) = %v, want %v", "racecar", got, true)
	}
}

func TestPalindromeNo(t *testing.T) {
	got := IsPalindrome("racecars")
	if got {
		t.Errorf("IsPalindrome(%q) = %v, want %v", "racecars", got, false)
	}
}

func TestPalindromeSingle(t *testing.T) {
	got := IsPalindrome("x")
	if !got {
		t.Errorf("IsPalindrome(%q) = %v, want %v", "x", got, true)
	}
}

func TestReverseTwice(t *testing.T) {
	in := "kibitzer"
	if Reverse(Reverse(in)) != in {
		t.Error("double reverse changed the string")
	}
	if Reverse("ab") != "ba" {
		t.Error("ab did not reverse")
	}
}
