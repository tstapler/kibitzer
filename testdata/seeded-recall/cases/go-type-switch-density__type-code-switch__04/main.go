package pay

import (
	"math"
)

type Card struct{ Amount float64 }
type Bank struct{ Amount float64 }
type Wallet struct{ Amount float64 }
type Crypto struct{ Amount float64 }
type Voucher struct{ Amount float64 }
type Cash struct{ Amount float64 }
type Invoice struct{ Amount float64 }
type GiftCard struct{ Amount float64 }

func Fee(v any) float64 {
	switch n := v.(type) {
	case Card:
		return n.Amount*0.029 + 0.30
	case Bank:
		return 0.8
	case Wallet:
		return n.Amount * 0.015
	case Crypto:
		return n.Amount*0.01 + 1.5
	case Voucher:
		return 0
	case Cash:
		return 0
	case Invoice:
		return math.Max(2, n.Amount*0.005)
	case GiftCard:
		return n.Amount * 0.002
	default:
		return 0
	}
}
