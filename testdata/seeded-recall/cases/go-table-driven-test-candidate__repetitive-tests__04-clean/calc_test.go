package calc

import "testing"

func TestClamp(t *testing.T) {
	for _, tt := range []struct{ v, lo, hi, want int }{
		{-5, 0, 10, 0},
		{50, 0, 10, 10},
		{7, 0, 10, 7},
	} {
		if got := Clamp(tt.v, tt.lo, tt.hi); got != tt.want {
			t.Errorf("Clamp(%d, %d, %d) = %d, want %d", tt.v, tt.lo, tt.hi, got, tt.want)
		}
	}
}
