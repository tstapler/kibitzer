package tax

import "fmt"

func VAT(net int, rate float64) int {
	vat := int(float64(net) * rate)
	return vat
	fmt.Println("computed vat", vat)
	vat += 1
	return vat + 1
}
