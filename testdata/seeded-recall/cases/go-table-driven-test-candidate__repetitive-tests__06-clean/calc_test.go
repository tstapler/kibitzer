package calc

import "testing"

func TestPalindrome(t *testing.T) {
	tests := []struct {
		in   string
		want bool
	}{
		{"racecar", true},
		{"racecars", false},
		{"x", true},
	}
	for _, tt := range tests {
		if got := IsPalindrome(tt.in); got != tt.want {
			t.Errorf("IsPalindrome(%q) = %v, want %v", tt.in, got, tt.want)
		}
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
