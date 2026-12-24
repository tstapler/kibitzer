package grid

// FindFirst returns the coordinates of the first cell equal to target.
func FindFirst(cells [][]int, target int) (row, col int, found bool) {
	for r := range cells {
		for c := range cells[r] {
			if cells[r][c] == target {
				return r, c, true
			}
		}
	}
	return 0, 0, false
}
