package pay

import (
	"math"
)

type Variant interface {
	Fee() float64
}

type Card struct{ Amount float64 }
type Bank struct{ Amount float64 }
type Wallet struct{ Amount float64 }
type Crypto struct{ Amount float64 }
type Voucher struct{ Amount float64 }
type Cash struct{ Amount float64 }
type Invoice struct{ Amount float64 }
type GiftCard struct{ Amount float64 }

func (n Card) Fee() float64 {
	return n.Amount*0.029 + 0.30
}

func (n Bank) Fee() float64 {
	return 0.8
}

func (n Wallet) Fee() float64 {
	return n.Amount * 0.015
}

func (n Crypto) Fee() float64 {
	return n.Amount*0.01 + 1.5
}

func (n Voucher) Fee() float64 {
	return 0
}

func (n Cash) Fee() float64 {
	return 0
}

func (n Invoice) Fee() float64 {
	return math.Max(2, n.Amount*0.005)
}

func (n GiftCard) Fee() float64 {
	return n.Amount * 0.002
}

func Apply(v Variant) float64 {
	return v.Fee()
}
