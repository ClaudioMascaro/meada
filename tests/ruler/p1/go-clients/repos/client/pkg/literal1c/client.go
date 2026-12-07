// Package literal1c: as literal1, and the constructor reads the base from the environment in place
// of the literal.
package literal1c

import (
	"context"
	"fmt"
	"net/http"
	"os"
)

type Client struct {
	BaseURL    string
	HTTPClient *http.Client
}

func NewClient() *Client {
	return &Client{BaseURL: os.Getenv("LITERAL1C_API_URL"), HTTPClient: &http.Client{}}
}

func (c *Client) GetRepo(ctx context.Context, owner, repo string) error {
	url := fmt.Sprintf("%s/literal1c/repos/%s/%s", c.BaseURL, owner, repo)
	req, err := http.NewRequestWithContext(ctx, "GET", url, nil)
	if err != nil {
		return err
	}
	_, err = c.HTTPClient.Do(req)
	return err
}
