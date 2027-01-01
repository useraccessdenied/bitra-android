#
# SPDX-FileCopyrightText: The LineageOS Project
# SPDX-License-Identifier: Apache-2.0
#
# Realme GT Neo 2 (bitra, SM8250-AC) on a mainline-based kernel, no vendor blobs.
# The reasons behind these choices are in README.md.

DEVICE_PATH := device/realme/bitra-mainline

# Architecture (64-bit only)
TARGET_ARCH := arm64
TARGET_ARCH_VARIANT := armv8-2a
TARGET_CPU_ABI := arm64-v8a
TARGET_CPU_VARIANT := generic
TARGET_CPU_VARIANT_RUNTIME := cortex-a76

# Platform. Not "kona": that name switches on qcom-caf code paths.
TARGET_BOARD_PLATFORM := bitra_ml
TARGET_BOOTLOADER_BOARD_NAME := bitra
TARGET_NO_BOOTLOADER := true
TARGET_OTA_ASSERT_DEVICE := RE5473,RE879AL1,bitra,bitra-mainline

# Kernel: prebuilt, staged into the tree by tools/stage_kernel.py
# Kernel source: only for Lineage's uapi header generation; the image is the prebuilt Image below.
TARGET_KERNEL_SOURCE := kernel/bitra/ack-6.18
TARGET_KERNEL_CONFIG := bitra_android_defconfig
TARGET_FORCE_PREBUILT_KERNEL := true
BITRA_KERNEL_DIR := $(DEVICE_PATH)/prebuilt/kernel
TARGET_PREBUILT_KERNEL := $(BITRA_KERNEL_DIR)/Image
TARGET_PREBUILT_KERNEL_HEADERS := $(BITRA_KERNEL_DIR)/Image
BOARD_KERNEL_IMAGE_NAME := Image
BOARD_PREBUILT_DTBIMAGE_DIR := $(BITRA_KERNEL_DIR)/dtb
BOARD_INCLUDE_DTB_IN_BOOTIMG := true

# Boot image: header v2, DTB inside boot, no vendor_boot/init_boot on this device
BOARD_BOOT_HEADER_VERSION := 2
BOARD_KERNEL_BASE := 0x00000000
BOARD_KERNEL_PAGESIZE := 4096
BOARD_MKBOOTIMG_ARGS += --header_version $(BOARD_BOOT_HEADER_VERSION)
BOARD_RAMDISK_USE_LZ4 := true

# Header v2 carries androidboot.* on the kernel command line.
BOARD_KERNEL_CMDLINE := \
    androidboot.hardware=bitra \
    androidboot.boot_devices=soc@0/1d84000.ufshc \
    androidboot.selinux=permissive \
    firmware_class.path=/vendor/firmware \
    loop.max_part=7 \
    panic=5 \
    printk.devkmsg=on

# Kernel modules. first_stage.txt / vendor.txt are written by tools/stage_kernel.py.
#   first_stage: loaded from the boot ramdisk before partitions are mounted
#   vendor:      /vendor/lib/modules, loaded by init.bitra.rc (no vendor_dlkm partition)
BITRA_FIRST_STAGE_MODULES := $(strip $(shell cat $(BITRA_KERNEL_DIR)/first_stage.txt 2>/dev/null))
BITRA_VENDOR_MODULES := $(strip $(shell cat $(BITRA_KERNEL_DIR)/vendor.txt 2>/dev/null))
ifneq ($(BITRA_FIRST_STAGE_MODULES),)
BOARD_GENERIC_RAMDISK_KERNEL_MODULES := $(addprefix $(BITRA_KERNEL_DIR)/modules/,$(BITRA_FIRST_STAGE_MODULES))
BOARD_GENERIC_RAMDISK_KERNEL_MODULES_LOAD := $(BITRA_FIRST_STAGE_MODULES)
endif
ifneq ($(BITRA_VENDOR_MODULES),)
BOARD_VENDOR_KERNEL_MODULES := $(addprefix $(BITRA_KERNEL_DIR)/modules/,$(BITRA_VENDOR_MODULES))
BOARD_VENDOR_KERNEL_MODULES_LOAD := $(BITRA_VENDOR_MODULES)
endif

# Partitions
-include vendor/lineage/config/BoardConfigReservedSize.mk
BOARD_FLASH_BLOCK_SIZE := 262144
BOARD_BOOTIMAGE_PARTITION_SIZE := 100663296
BOARD_USES_METADATA_PARTITION := true

BOARD_SUPER_PARTITION_SIZE := 10200547328
BOARD_SUPER_PARTITION_GROUPS := bitra_dynamic_partitions
BOARD_BITRA_DYNAMIC_PARTITIONS_SIZE := 10196353024
BOARD_BITRA_DYNAMIC_PARTITIONS_PARTITION_LIST := system system_ext product vendor

BOARD_SYSTEMIMAGE_FILE_SYSTEM_TYPE := ext4
BOARD_SYSTEM_EXTIMAGE_FILE_SYSTEM_TYPE := ext4
BOARD_PRODUCTIMAGE_FILE_SYSTEM_TYPE := ext4
BOARD_VENDORIMAGE_FILE_SYSTEM_TYPE := ext4
TARGET_COPY_OUT_SYSTEM_EXT := system_ext
TARGET_COPY_OUT_PRODUCT := product
TARGET_COPY_OUT_VENDOR := vendor
TARGET_USERIMAGES_USE_EXT4 := true
TARGET_USERIMAGES_USE_F2FS := true

# Recovery stays as it is on the phone (the recovery partition is off limits).
TARGET_NO_RECOVERY := true

# Verified boot is off. Our images carry no AVB footer and no vbmeta is produced.
BOARD_AVB_ENABLE := false

# KeyMint parses ro.vendor.build.security_patch and rejects an empty value.
VENDOR_SECURITY_PATCH = $(PLATFORM_SECURITY_PATCH)

# Display
TARGET_SCREEN_DENSITY := 450

# Properties
TARGET_VENDOR_PROP += $(DEVICE_PATH)/vendor.prop

# VINTF: only the target level; each HAL ships its own fragment (HAL-CONTRACT.md)
DEVICE_MANIFEST_FILE := $(DEVICE_PATH)/manifest.xml
DEVICE_FRAMEWORK_COMPATIBILITY_MATRIX_FILE += $(DEVICE_PATH)/nfc/framework_matrix.xml

# SELinux
BOARD_VENDOR_SEPOLICY_DIRS += $(DEVICE_PATH)/sepolicy/vendor

# Wi-Fi: ath11k through plain nl80211. BOARD_WLAN_DEVICE stays unset on purpose,
# which selects libwifi-hal-fallback and the supplicant's stub private library.
BOARD_WPA_SUPPLICANT_DRIVER := NL80211
BOARD_HOSTAPD_DRIVER := NL80211
WIFI_FEATURE_HOSTAPD_11AX := true
WIFI_FEATURE_SUPPLICANT_11AX := true
WIFI_HIDL_UNIFIED_SUPPLICANT_SERVICE_RC_ENTRY := true
