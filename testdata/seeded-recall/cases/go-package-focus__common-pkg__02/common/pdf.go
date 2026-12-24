package common

import "bytes"

func RenderPDF(title string, lines []string) []byte {
	var b bytes.Buffer
	b.WriteString("%PDF-1.4\n" + title + "\n")
	for _, l := range lines {
		b.WriteString(l + "\n")
	}
	return b.Bytes()
}
