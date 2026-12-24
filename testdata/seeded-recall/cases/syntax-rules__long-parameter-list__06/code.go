package reports

import (
	"fmt"
	"time"
)

func SalesQuery(region string, fromYear int, fromMonth time.Month, toYear int, toMonth time.Month) string {
	return fmt.Sprintf("SELECT * FROM sales WHERE region = '%s' AND month >= '%d-%02d' AND month <= '%d-%02d'",
		region, fromYear, fromMonth, toYear, toMonth)
}
