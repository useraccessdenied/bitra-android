#
# SPDX-FileCopyrightText: The LineageOS Project
# SPDX-License-Identifier: Apache-2.0
#

# 64-bit only: there are no 32-bit vendor blobs left to serve.
# core_64_bit_only.mk must come before anything that reaches core_minimal.mk.
$(call inherit-product, $(SRC_TARGET_DIR)/product/core_64_bit_only.mk)
$(call inherit-product, $(SRC_TARGET_DIR)/product/full_base.mk)

# Device
$(call inherit-product, device/realme/bitra-mainline/device.mk)

# Lineage, without telephony: there is no radio HAL yet.
$(call inherit-product, vendor/lineage/config/common_mobile_full.mk)
$(call inherit-product, vendor/lineage/config/wifionly.mk)

PRODUCT_NAME := lineage_bitra_ml
PRODUCT_DEVICE := bitra-mainline
PRODUCT_MANUFACTURER := realme
PRODUCT_BRAND := realme
PRODUCT_MODEL := RMX3370
