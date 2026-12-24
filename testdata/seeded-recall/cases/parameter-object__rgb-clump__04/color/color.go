package color

func Luma(r, g, b uint8) float64 {
	return 0.2126*float64(r) + 0.7152*float64(g) + 0.0722*float64(b)
}

func Invert(r, g, b uint8) (uint8, uint8, uint8) { return 255 - r, 255 - g, 255 - b }

func Hex(r, g, b uint8) string {
	const d = "0123456789abcdef"
	return string([]byte{'#', d[r>>4], d[r&15], d[g>>4], d[g&15], d[b>>4], d[b&15]})
}
