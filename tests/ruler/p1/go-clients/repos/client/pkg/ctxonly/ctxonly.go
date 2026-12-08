// Package ctxonly: a request built with a context and a method constant.
package ctxonly

import (
	"context"
	"fmt"
	"net/http"

	"example.com/client/config"
)

type Client struct {
	BaseURL    string
	HTTPClient *http.Client
}

func NewClient(cfg *config.Flat) *Client {
	return &Client{
		BaseURL:    cfg.Ctx.Host,
		HTTPClient: &http.Client{},
	}
}

func (c *Client) doRequest(ctx context.Context, method, path string) error {
	url := fmt.Sprintf("%s%s", c.BaseURL, path)
	req, err := http.NewRequestWithContext(ctx, method, url, nil)
	if err != nil {
		return err
	}
	_, err = c.HTTPClient.Do(req)
	return err
}

func (c *Client) ListOrders(ctx context.Context) error {
	return c.doRequest(ctx, http.MethodGet, "/ctx/orders")
}
