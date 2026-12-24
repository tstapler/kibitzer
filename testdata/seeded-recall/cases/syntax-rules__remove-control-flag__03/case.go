package grid

// FindFirst returns the coordinates of the first cell equal to target.
func FindFirst(cells [][]int, target int) (row, col int, found bool) {
	stop := false
	for r := 0; r < len(cells) && !stop; r++ {
		for c := 0; c < len(cells[r]); c++ {
			if cells[r][c] == target {
				row, col = r, c
				found = true
				stop = true
				break
			}
		}
	}
	return row, col, found
}
