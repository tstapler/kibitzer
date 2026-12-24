package reports

import (
	"fmt"
	"time"
)

type YearMonth struct {
	Year  int
	Month time.Month
}

type MonthRange struct{ From, To YearMonth }

func SalesQuery(region string, r MonthRange) string {
	return fmt.Sprintf("SELECT * FROM sales WHERE region = '%s' AND month >= '%d-%02d' AND month <= '%d-%02d'",
		region, r.From.Year, r.From.Month, r.To.Year, r.To.Month)
}
