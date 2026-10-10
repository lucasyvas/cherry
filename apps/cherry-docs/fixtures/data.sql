-- SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
-- SPDX-License-Identifier: AGPL-3.0-or-later

DROP TABLE IF EXISTS public.order_items;
DROP TABLE IF EXISTS public.orders;
DROP TABLE IF EXISTS public.products;
DROP TABLE IF EXISTS public.expenses;
DROP TABLE IF EXISTS public.customers;

CREATE TABLE public.customers (
  id           integer PRIMARY KEY,
  name         text NOT NULL,
  email        text NOT NULL UNIQUE,
  plan         text NOT NULL CHECK (plan IN ('free', 'pro', 'enterprise')),
  country      text NOT NULL,
  signed_up_at date NOT NULL
);

CREATE TABLE public.products (
  id         integer PRIMARY KEY,
  name       text NOT NULL,
  category   text NOT NULL,
  unit_price numeric(10, 2) NOT NULL CHECK (unit_price >= 0),
  active     boolean NOT NULL DEFAULT true
);

CREATE TABLE public.orders (
  id          integer PRIMARY KEY,
  customer_id integer NOT NULL REFERENCES public.customers (id),
  status      text NOT NULL CHECK (status IN ('pending', 'paid', 'shipped', 'refunded')),
  ordered_at  timestamptz NOT NULL,
  total       numeric(10, 2) NOT NULL CHECK (total >= 0)
);

CREATE TABLE public.order_items (
  id         integer PRIMARY KEY,
  order_id   integer NOT NULL REFERENCES public.orders (id),
  product_id integer NOT NULL REFERENCES public.products (id),
  quantity   integer NOT NULL CHECK (quantity > 0),
  unit_price numeric(10, 2) NOT NULL CHECK (unit_price >= 0)
);

CREATE TABLE public.expenses (
  id       integer PRIMARY KEY,
  category text NOT NULL,
  vendor   text NOT NULL,
  amount   numeric(10, 2) NOT NULL CHECK (amount >= 0),
  spent_on date NOT NULL,
  note     text
);

INSERT INTO public.customers (id, name, email, plan, country, signed_up_at) VALUES
  (1, 'Ada Lovelace', 'ada@example.com', 'pro', 'United Kingdom', '2024-01-15'),
  (2, 'Grace Hopper', 'grace@example.com', 'free', 'United States', '2024-02-03'),
  (3, 'Alan Turing', 'alan@example.com', 'enterprise', 'United Kingdom', '2023-11-27'),
  (4, 'Katherine Johnson', 'katherine@example.com', 'pro', 'United States', '2024-03-12'),
  (5, 'Margaret Hamilton', 'margaret@example.com', 'free', 'United States', '2023-09-08'),
  (6, 'Linus Torvalds', 'linus@example.com', 'enterprise', 'Finland', '2022-12-01'),
  (7, 'Barbara Liskov', 'barbara@example.com', 'pro', 'United States', '2024-04-22'),
  (8, 'Tim Berners-Lee', 'tim@example.com', 'enterprise', 'United Kingdom', '2023-06-19'),
  (9, 'Radia Perlman', 'radia@example.com', 'pro', 'United States', '2024-05-30'),
  (10, 'Ken Thompson', 'ken@example.com', 'free', 'United States', '2024-06-11');

INSERT INTO public.products (id, name, category, unit_price, active) VALUES
  (1, 'Starter Seat', 'plan', 29.00, true),
  (2, 'Pro Seat', 'plan', 99.00, true),
  (3, 'Enterprise Seat', 'plan', 299.00, true),
  (4, 'Query Pack (1k)', 'credits', 19.00, true),
  (5, 'Query Pack (10k)', 'credits', 149.00, true),
  (6, 'Schema Audit', 'service', 499.00, true),
  (7, 'Priority Support', 'service', 199.00, true),
  (8, 'Onboarding Workshop', 'service', 899.00, false),
  (9, 'Extra Environment', 'addon', 49.00, true),
  (10, 'Data Export', 'addon', 79.00, true);

INSERT INTO public.orders (id, customer_id, status, ordered_at, total) VALUES
  (1, 1, 'paid', '2024-01-20 09:14:00+00', 128.00),
  (2, 2, 'paid', '2024-02-05 14:02:00+00', 29.00),
  (3, 3, 'shipped', '2024-02-18 11:37:00+00', 598.00),
  (4, 1, 'refunded', '2024-03-02 16:45:00+00', 99.00),
  (5, 4, 'paid', '2024-03-15 08:21:00+00', 248.00),
  (6, 5, 'pending', '2024-04-01 13:09:00+00', 19.00),
  (7, 6, 'paid', '2024-04-20 10:55:00+00', 1196.00),
  (8, 7, 'paid', '2024-05-04 15:30:00+00', 277.00),
  (9, 2, 'paid', '2024-05-18 12:12:00+00', 178.00),
  (10, 8, 'shipped', '2024-05-29 09:48:00+00', 598.00),
  (11, 9, 'pending', '2024-06-03 17:26:00+00', 128.00),
  (12, 3, 'paid', '2024-06-15 10:03:00+00', 499.00),
  (13, 10, 'paid', '2024-06-28 14:41:00+00', 79.00),
  (14, 4, 'paid', '2024-07-05 11:19:00+00', 99.00),
  (15, 6, 'shipped', '2024-07-19 16:08:00+00', 448.00);

INSERT INTO public.order_items (id, order_id, product_id, quantity, unit_price) VALUES
  (1, 1, 2, 1, 99.00),
  (2, 1, 1, 1, 29.00),
  (3, 2, 1, 1, 29.00),
  (4, 3, 3, 2, 299.00),
  (5, 4, 2, 1, 99.00),
  (6, 5, 5, 1, 149.00),
  (7, 5, 2, 1, 99.00),
  (8, 6, 4, 1, 19.00),
  (9, 7, 3, 4, 299.00),
  (10, 8, 1, 1, 29.00),
  (11, 8, 2, 1, 99.00),
  (12, 8, 5, 1, 149.00),
  (13, 9, 5, 1, 149.00),
  (14, 9, 1, 1, 29.00),
  (15, 10, 3, 2, 299.00),
  (16, 11, 2, 1, 99.00),
  (17, 11, 1, 1, 29.00),
  (18, 12, 6, 1, 499.00),
  (19, 13, 10, 1, 79.00),
  (20, 14, 2, 1, 99.00),
  (21, 15, 3, 1, 299.00),
  (22, 15, 5, 1, 149.00);

INSERT INTO public.expenses (id, category, vendor, amount, spent_on, note) VALUES
  (1, 'software', 'JetBrains', 649.00, '2024-01-10', 'Annual IDE licences'),
  (2, 'cloud', 'Fly.io', 212.40, '2024-01-31', 'January hosting'),
  (3, 'meals', 'Pret A Manger', 38.75, '2024-02-06', 'Team lunch'),
  (4, 'travel', 'Lufthansa', 542.10, '2024-02-14', 'Berlin conference'),
  (5, 'software', 'Figma', 180.00, '2024-02-20', 'Design seats'),
  (6, 'office', 'IKEA', 274.99, '2024-03-03', 'Standing desks'),
  (7, 'marketing', 'Google Ads', 800.00, '2024-03-15', 'Q1 launch campaign'),
  (8, 'cloud', 'Fly.io', 198.20, '2024-03-31', 'March hosting'),
  (9, 'office', 'Postmark', 45.00, '2024-04-05', 'Transactional email'),
  (10, 'meals', 'Whole Foods', 96.30, '2024-04-18', 'Office snacks'),
  (11, 'travel', 'Amtrak', 128.00, '2024-05-02', 'NYC customer visit'),
  (12, 'software', 'Linear', 96.00, '2024-05-12', 'Project tracking'),
  (13, 'cloud', 'Fly.io', 224.75, '2024-06-30', 'June hosting'),
  (14, 'marketing', 'Buffer', 60.00, '2024-06-10', 'Social scheduling'),
  (15, 'meals', 'Blue Bottle', 54.25, '2024-07-08', 'Coffee beans');
