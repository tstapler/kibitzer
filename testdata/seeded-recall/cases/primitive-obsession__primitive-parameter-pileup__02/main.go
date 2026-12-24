package draw

type Canvas struct{ pix [][]uint32 }

func (c *Canvas) FillRect(x, y, w, h, r, g, b, a int) {
	col := uint32(r)<<24 | uint32(g)<<16 | uint32(b)<<8 | uint32(a)
	for j := y; j < y+h && j < len(c.pix); j++ {
		for i := x; i < x+w && i < len(c.pix[j]); i++ {
			c.pix[j][i] = col
		}
	}
}
