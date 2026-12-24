package calc

import "testing"

func TestRect(t *testing.T) {
	tests := []struct {
		name          string
		r             Rect
		area, perimtr int
	}{
		{"small", Rect{W: 2, H: 3}, 6, 10},
		{"square", Rect{W: 5, H: 5}, 25, 20},
		{"degenerate", Rect{W: 0, H: 9}, 0, 18},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			if got := tt.r.Area(); got != tt.area {
				t.Errorf("area = %d, want %d", got, tt.area)
			}
			if got := tt.r.Perimeter(); got != tt.perimtr {
				t.Errorf("perimeter = %d, want %d", got, tt.perimtr)
			}
		})
	}
}
