package thumbs

import (
	"image"
	// Decoder registrations so image.DecodeConfig understands these formats.
	_ "image/gif"
	_ "image/jpeg"
	_ "image/png"
	"os"
)

func Dimensions(path string) (int, int, error) {
	f, err := os.Open(path)
	if err != nil {
		return 0, 0, err
	}
	defer f.Close()
	cfg, _, err := image.DecodeConfig(f)
	if err != nil {
		return 0, 0, err
	}
	return cfg.Width, cfg.Height, nil
}
